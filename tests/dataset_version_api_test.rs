//! Integration tests for DatasetApi version methods (mockito fake backend).

use vt_cli::api::connect_client::{ClientConfig, VTClient};
use vt_cli::api::DatasetApi;

fn client_for(server: &mockito::Server) -> VTClient {
    VTClient::new(ClientConfig {
        base_url: server.url(),
        token: None,
        timeout: 30,
    })
    .unwrap()
}

#[tokio::test]
async fn get_version_parses_detail() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.DatasetService/GetVersion")
        .match_body(mockito::Matcher::JsonString(
            r#"{"datasetId":"ds_1","versionId":"ver_1"}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"success":true,"data":{"id":"ver_1","datasetId":"ds_1","name":"v1",
               "isReleased":true,"status":3,"imageCount":120,"labeledCount":100,
               "createdAt":1735689600,"auditUser":"alice"}}"#,
        )
        .create_async()
        .await;

    let client = client_for(&server);
    let detail = DatasetApi::get_version(&client, "ds_1", "ver_1")
        .await
        .unwrap();

    assert_eq!(detail.id, "ver_1");
    assert_eq!(detail.dataset_id, "ds_1");
    assert_eq!(detail.name, "v1");
    assert_eq!(detail.image_count, 120);
    assert!(detail.is_released_version());
    assert_eq!(detail.status_label(), "released");
    mock.assert_async().await;
}

#[tokio::test]
async fn get_version_missing_fields_default() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("POST", "/connect/vt.service.v1.DatasetService/GetVersion")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"data":{"id":"ver_2","name":"v2"}}"#)
        .create_async()
        .await;

    let client = client_for(&server);
    let detail = DatasetApi::get_version(&client, "ds_1", "ver_2")
        .await
        .unwrap();
    assert_eq!(detail.status, None);
    assert!(!detail.is_released_version());
    assert_eq!(detail.status_label(), "unreleased");
}

#[tokio::test]
async fn get_version_is_released_fallback_without_status() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("POST", "/connect/vt.service.v1.DatasetService/GetVersion")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"data":{"id":"ver_3","name":"v3","isReleased":true}}"#)
        .create_async()
        .await;

    let client = client_for(&server);
    let detail = DatasetApi::get_version(&client, "ds_1", "ver_3")
        .await
        .unwrap();
    assert!(detail.is_released_version());
    assert_eq!(detail.status_label(), "released");
}

#[tokio::test]
async fn delete_version_sends_camel_case_ids() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock(
            "POST",
            "/connect/vt.service.v1.DatasetService/DeleteVersion",
        )
        .match_body(mockito::Matcher::JsonString(
            r#"{"datasetId":"ds_1","versionId":"ver_1"}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"message":"Version deleted"}"#)
        .create_async()
        .await;

    let client = client_for(&server);
    DatasetApi::delete_version(&client, "ds_1", "ver_1")
        .await
        .unwrap();
    mock.assert_async().await;
}
