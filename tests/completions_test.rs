//! Dynamic-completion candidate sources (mockito) — one test per source:
//! dataset, dataset version, model, training job, device, stream, eval job,
//! tune job.

use vt_cli::api::connect_client::{ClientConfig, VTClient};
use vt_cli::api::InferenceClient;
use vt_cli::cli::completions;

fn client_for(server: &mockito::Server) -> VTClient {
    VTClient::new(ClientConfig {
        base_url: server.url(),
        token: None,
        timeout: 30,
    })
    .unwrap()
}

fn values(cands: &[clap_complete::engine::CompletionCandidate]) -> Vec<String> {
    cands
        .iter()
        .map(|c| c.get_value().to_string_lossy().into_owned())
        .collect()
}

/// The help text riding on the candidate with the given value, if any.
fn help_of(cands: &[clap_complete::engine::CompletionCandidate], value: &str) -> Option<String> {
    cands
        .iter()
        .find(|c| c.get_value().to_string_lossy() == value)
        .and_then(|c| c.get_help().map(|h| h.to_string()))
}

fn inference_client_for(server: &mockito::Server) -> InferenceClient {
    InferenceClient::new(server.url().as_str(), None)
}

#[tokio::test]
async fn dataset_candidates_return_ids_and_names() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.DatasetService/ListDatasets")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"success":true,"data":[{"id":"ds_1","name":"alpha"},{"id":"ds_2","name":"beta"}],"pagination":{"total":2}}"#,
        )
        .create_async()
        .await;

    let client = client_for(&server);
    let cands = completions::dataset_candidates(&client).await;
    let values = values(&cands);
    assert!(
        values.contains(&"ds_1".to_string()) && values.contains(&"ds_2".to_string()),
        "{values:?}"
    );
    // Dataset names ride along as help text.
    let alpha = cands
        .iter()
        .find(|c| c.get_value().to_string_lossy() == "ds_1")
        .unwrap();
    assert_eq!(
        alpha.get_help().map(|h| h.to_string()),
        Some("alpha".to_string())
    );
}

#[tokio::test]
async fn dataset_candidates_degrade_to_empty_on_error() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.DatasetService/ListDatasets")
        .with_status(500)
        .create_async()
        .await;
    let client = client_for(&server);
    let cands = completions::dataset_candidates(&client).await;
    assert!(cands.is_empty());
}

#[tokio::test]
async fn model_candidates_return_ids_and_names() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.ModelService/ListModels")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"success":true,"data":[{"id":"m_1","name":"alpha"},{"id":"m_2","name":"beta"}],"pagination":{"total":2}}"#,
        )
        .create_async()
        .await;

    let client = client_for(&server);
    let cands = completions::model_candidates(&client).await;
    let values = values(&cands);
    assert!(
        values.contains(&"m_1".to_string()) && values.contains(&"m_2".to_string()),
        "{values:?}"
    );
    let alpha = cands
        .iter()
        .find(|c| c.get_value().to_string_lossy() == "m_1")
        .unwrap();
    assert_eq!(
        alpha.get_help().map(|h| h.to_string()),
        Some("alpha".to_string())
    );
}

#[tokio::test]
async fn model_candidates_degrade_to_empty_on_error() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.ModelService/ListModels")
        .with_status(500)
        .create_async()
        .await;
    let client = client_for(&server);
    let cands = completions::model_candidates(&client).await;
    assert!(cands.is_empty());
}

#[tokio::test]
async fn dataset_version_candidates_scoped_by_dataset() {
    // Completer source: DatasetApi::list_versions →
    // DatasetService/ListVersions with camelCase {datasetId, page, pageSize}.
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.DatasetService/ListVersions")
        .match_body(mockito::Matcher::JsonString(
            r#"{"datasetId":"ds_1","page":1,"pageSize":100}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"data":[{"id":"ver_1","name":"v1"}]}"#)
        .create_async()
        .await;

    let client = client_for(&server);
    let cands = completions::dataset_version_candidates(&client, "ds_1").await;
    let values = values(&cands);
    assert!(values.contains(&"ver_1".to_string()), "{values:?}");
    assert_eq!(help_of(&cands, "ver_1"), Some("v1".to_string()));
}

#[tokio::test]
async fn training_job_candidates_return_ids_and_status() {
    // Completer source: unary_call("vt.service.v1.TrainingService",
    // "ListTrainingJobs") reading data[].id (help = status).
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock(
            "POST",
            "/connect/vt.service.v1.TrainingService/ListTrainingJobs",
        )
        .match_body(mockito::Matcher::JsonString(
            r#"{"page":1,"pageSize":100}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"data":[{"id":"job_1","status":"running"}]}"#)
        .create_async()
        .await;

    let client = client_for(&server);
    let cands = completions::training_job_candidates(&client).await;
    let values = values(&cands);
    assert!(values.contains(&"job_1".to_string()), "{values:?}");
    assert_eq!(help_of(&cands, "job_1"), Some("running".to_string()));
}

#[tokio::test]
async fn device_candidates_return_ids_and_names() {
    // Completer source: unary_call("vt.service.v1.DeviceService",
    // "ListDevices") reading data[].id (help = name).
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.DeviceService/ListDevices")
        .match_body(mockito::Matcher::JsonString(
            r#"{"page":1,"pageSize":100}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"data":[{"id":"dev_1","name":"gate"}]}"#)
        .create_async()
        .await;

    let client = client_for(&server);
    let cands = completions::device_candidates(&client).await;
    let values = values(&cands);
    assert!(values.contains(&"dev_1".to_string()), "{values:?}");
    assert_eq!(help_of(&cands, "dev_1"), Some("gate".to_string()));
}

#[tokio::test]
async fn stream_candidates_return_ids() {
    // Completer source: InferenceClient::list_streams →
    // inference.StreamService/ListStreams reading streams[].stream_id.
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/inference.StreamService/ListStreams")
        .match_body(mockito::Matcher::JsonString("{}".into()))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"streams":[{"streamId":"st_1","status":"running"}]}"#)
        .create_async()
        .await;

    let client = inference_client_for(&server);
    let cands = completions::stream_candidates(&client).await;
    let values = values(&cands);
    assert!(values.contains(&"st_1".to_string()), "{values:?}");
}

#[tokio::test]
async fn eval_job_candidates_return_ids_and_status() {
    // Completer source: InferenceClient::list_eval_jobs →
    // inference.EvalService/ListEvalJobs reading jobs[].job_id (help = status).
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/inference.EvalService/ListEvalJobs")
        .match_body(mockito::Matcher::JsonString("{}".into()))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"jobs":[{"jobId":"job_1","modelId":"m_1","status":"done"}]}"#)
        .create_async()
        .await;

    let client = inference_client_for(&server);
    let cands = completions::eval_job_candidates(&client).await;
    let values = values(&cands);
    assert!(values.contains(&"job_1".to_string()), "{values:?}");
    assert_eq!(help_of(&cands, "job_1"), Some("done".to_string()));
}

#[tokio::test]
async fn tuning_job_candidates_return_ids_and_status() {
    // Completer source: InferenceClient::list_tuning_jobs →
    // inference.TuningService/ListTuningJobs reading jobs[].job_id
    // (help = status).
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/inference.TuningService/ListTuningJobs")
        .match_body(mockito::Matcher::JsonString("{}".into()))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"jobs":[{"jobId":"tj_1","modelId":"m_1","status":"completed"}]}"#)
        .create_async()
        .await;

    let client = inference_client_for(&server);
    let cands = completions::tuning_job_candidates(&client).await;
    let values = values(&cands);
    assert!(values.contains(&"tj_1".to_string()), "{values:?}");
    assert_eq!(help_of(&cands, "tj_1"), Some("completed".to_string()));
}
