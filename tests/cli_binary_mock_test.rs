//! Binary-level CLI tests against a mockito fake backend.
//! (e2e_cli_binary_test.rs targets a live server and is #[ignore]-marked;
//! these run under plain `cargo test`.)

use std::process::Stdio;
use tokio::process::Command;

/// Spawn the built vt-cli binary with VT_SERVER/VT_API_KEY pointed at the
/// given fake backend. The child's stdin is null (EOF), so it is always
/// non-interactive regardless of the parent's terminal — which is exactly
/// what the delete-refusal tests rely on.
async fn run_cli(server_url: &str, args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_vt-cli"))
        .env("VT_SERVER", server_url)
        .env("VT_API_KEY", "test-key")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .expect("failed to spawn vt-cli");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[tokio::test]
async fn dataset_version_get_prints_status_and_counts() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.DatasetService/GetVersion")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"success":true,"data":{"id":"ver_1","datasetId":"ds_1","name":"v1",
               "status":3,"imageCount":120,"labeledCount":100,"createdAt":1735689600}}"#,
        )
        .create_async()
        .await;

    let (ok, stdout, stderr) = run_cli(
        server.url().as_str(),
        &["dataset", "version", "get", "ds_1", "ver_1"],
    )
    .await;
    assert!(ok, "command failed. stderr:\n{stderr}");
    assert!(
        stdout.contains("released"),
        "stdout must show status: {stdout}"
    );
    assert!(
        stdout.contains("120"),
        "stdout must show image count: {stdout}"
    );
    assert!(
        stdout.contains("v1"),
        "stdout must show version name: {stdout}"
    );
}

const GET_VER_200_UNRELEASED: &str =
    r#"{"success":true,"data":{"id":"ver_1","datasetId":"ds_1","name":"v1","status":1}}"#;
const GET_VER_200_RELEASED: &str =
    r#"{"success":true,"data":{"id":"ver_1","datasetId":"ds_1","name":"v1","status":3}}"#;
const DEL_VER_200: &str = r#"{"success":true,"message":"Version deleted"}"#;

async fn mock_get_version(server: &mut mockito::Server, body: &'static str) -> mockito::Mock {
    server
        .mock("POST", "/connect/vt.service.v1.DatasetService/GetVersion")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(body)
        .create_async()
        .await
}

#[tokio::test]
async fn version_delete_refuses_non_interactive_without_yes() {
    let mut server = mockito::Server::new_async().await;
    let get_m = mock_get_version(&mut server, GET_VER_200_UNRELEASED).await;
    // The delete endpoint must never be hit.
    let del_m = server
        .mock(
            "POST",
            "/connect/vt.service.v1.DatasetService/DeleteVersion",
        )
        .expect(0)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(DEL_VER_200)
        .create_async()
        .await;

    let (ok, _stdout, stderr) = run_cli(
        server.url().as_str(),
        &["dataset", "version", "delete", "ds_1", "ver_1"],
    )
    .await;
    assert!(
        !ok,
        "delete without --yes must fail in non-interactive mode"
    );
    assert!(
        stderr.contains("refusing"),
        "stderr must explain refusal: {stderr}"
    );
    assert!(
        stderr.contains("--yes"),
        "stderr must hint at --yes: {stderr}"
    );
    get_m.assert_async().await;
    del_m.assert_async().await;
}

#[tokio::test]
async fn version_delete_with_yes_deletes_unreleased_version() {
    let mut server = mockito::Server::new_async().await;
    let get_m = mock_get_version(&mut server, GET_VER_200_UNRELEASED).await;
    let del_m = server
        .mock(
            "POST",
            "/connect/vt.service.v1.DatasetService/DeleteVersion",
        )
        .match_body(mockito::Matcher::JsonString(
            r#"{"datasetId":"ds_1","versionId":"ver_1"}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(DEL_VER_200)
        .create_async()
        .await;

    let (ok, _stdout, stderr) = run_cli(
        server.url().as_str(),
        &["dataset", "version", "delete", "ds_1", "ver_1", "--yes"],
    )
    .await;
    assert!(ok, "stderr:\n{stderr}");
    assert!(stderr.contains("deleted successfully"), "{stderr}");
    get_m.assert_async().await;
    del_m.assert_async().await;
}

#[tokio::test]
async fn version_delete_warns_when_released() {
    let mut server = mockito::Server::new_async().await;
    let get_m = mock_get_version(&mut server, GET_VER_200_RELEASED).await;
    let del_m = server
        .mock(
            "POST",
            "/connect/vt.service.v1.DatasetService/DeleteVersion",
        )
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(DEL_VER_200)
        .create_async()
        .await;

    let (ok, _stdout, stderr) = run_cli(
        server.url().as_str(),
        &["dataset", "version", "delete", "ds_1", "ver_1", "--yes"],
    )
    .await;
    assert!(ok, "stderr:\n{stderr}");
    assert!(
        stderr.contains("RELEASED"),
        "released version must be warned about: {stderr}"
    );
    get_m.assert_async().await;
    del_m.assert_async().await;
}

#[tokio::test]
async fn dataset_delete_refuses_non_interactive_without_yes() {
    let mut server = mockito::Server::new_async().await;
    let del_m = server
        .mock(
            "POST",
            "/connect/vt.service.v1.DatasetService/DeleteDataset",
        )
        .expect(0)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"message":"Dataset deleted"}"#)
        .create_async()
        .await;

    let (ok, _stdout, stderr) =
        run_cli(server.url().as_str(), &["dataset", "delete", "ds_1"]).await;
    assert!(!ok);
    assert!(stderr.contains("refusing"), "{stderr}");
    assert!(stderr.contains("--yes"), "{stderr}");
    del_m.assert_async().await;
}

#[tokio::test]
async fn dataset_delete_with_yes_succeeds() {
    let mut server = mockito::Server::new_async().await;
    let del_m = server
        .mock(
            "POST",
            "/connect/vt.service.v1.DatasetService/DeleteDataset",
        )
        .match_body(mockito::Matcher::JsonString(
            r#"{"datasetId":"ds_1"}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"message":"Dataset deleted"}"#)
        .create_async()
        .await;

    let (ok, _stdout, stderr) = run_cli(
        server.url().as_str(),
        &["dataset", "delete", "ds_1", "--yes"],
    )
    .await;
    assert!(ok, "stderr:\n{stderr}");
    assert!(stderr.contains("deleted successfully"), "{stderr}");
    del_m.assert_async().await;
}

#[tokio::test]
async fn completions_bash_smoke() {
    // No server needed: completion registration never touches the network.
    let (ok, stdout, stderr) = run_cli("", &["completions", "--shell", "bash"]).await;
    assert!(ok, "stderr:\n{stderr}");
    // Dynamic registration: the script binds a completer function to the
    // binary and re-invokes `vt-cli` for candidates at completion time, so no
    // subcommand list is embedded anymore.
    assert!(
        stdout.contains("_clap_complete_vt_cli"),
        "expected dynamic bash completion function: {stdout}"
    );
    assert!(
        stdout.contains("vt-cli"),
        "must register completion for vt-cli: {stdout}"
    );
    assert!(
        !stdout.starts_with('\n'),
        "registration output must not start with a blank line"
    );
}

#[tokio::test]
async fn completions_bash_smoke_registers_dynamic_hook() {
    // No server needed: registration only emits the hook script.
    let (ok, stdout, stderr) = run_cli("", &["completions", "--shell", "bash"]).await;
    assert!(ok, "stderr:\n{stderr}");
    // The dynamic hook re-invokes this binary with VT_CLI_COMPLETE=bash;
    // candidates are fetched by the CLI itself. (The plain binary-name
    // registration is already asserted by completions_bash_smoke.)
    assert!(
        stdout.contains("VT_CLI_COMPLETE=\"bash\""),
        "dynamic hook env must use the tool-specific var: {stdout}"
    );
    assert!(
        stdout.contains("_CLAP_COMPLETE_INDEX"),
        "dynamic hook must forward the cursor index: {stdout}"
    );
}

#[tokio::test]
async fn completions_zsh_smoke() {
    let (ok, stdout, stderr) = run_cli("", &["completions", "--shell", "zsh"]).await;
    assert!(ok, "stderr:\n{stderr}");
    assert!(
        stdout.contains("#compdef"),
        "expected zsh completion header: {stdout}"
    );
}

/// Like `run_cli` but returns the raw process exit code.
async fn run_cli_status(server_url: &str, args: &[&str]) -> i32 {
    let out = Command::new(env!("CARGO_BIN_EXE_vt-cli"))
        .env("VT_SERVER", server_url)
        .env("VT_API_KEY", "test-key")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .expect("failed to spawn vt-cli");
    out.status.code().unwrap_or(-1)
}

#[tokio::test]
async fn non_interactive_refusal_exits_6() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock(
            "POST",
            "/connect/vt.service.v1.DatasetService/DeleteDataset",
        )
        .expect(0)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"message":"Dataset deleted"}"#)
        .create_async()
        .await;
    let code = run_cli_status(server.url().as_str(), &["dataset", "delete", "ds_1"]).await;
    assert_eq!(code, 6, "SafetyRefusal must exit 6");
}

#[tokio::test]
async fn dataset_create_sends_backend_codes_from_enum_names() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock(
            "POST",
            "/connect/vt.service.v1.DatasetService/CreateDataset",
        )
        .match_body(mockito::Matcher::JsonString(
            r#"{"name":"myscene","scene":1,"labelType":1200}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"id":"ds_new"}"#)
        .create_async()
        .await;

    let (ok, _stdout, stderr) = run_cli(
        server.url().as_str(),
        &[
            "dataset",
            "create",
            "--name",
            "myscene",
            "--scene",
            "indoor",
            "--label-type",
            "detection",
        ],
    )
    .await;
    assert!(ok, "stderr:\n{stderr}");
    mock.assert_async().await;
}

#[tokio::test]
async fn dataset_create_rejects_numeric_label_type() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock(
            "POST",
            "/connect/vt.service.v1.DatasetService/CreateDataset",
        )
        .expect(0)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"id":"ds_new"}"#)
        .create_async()
        .await;

    let code = run_cli_status(
        server.url().as_str(),
        &["dataset", "create", "--name", "x", "--label-type", "0"],
    )
    .await;
    assert_eq!(code, 2, "numeric label type must be a clap usage error");
}

/// `run_cli` with extra environment variables (e.g. VT_OUTPUT_FORMAT).
async fn run_cli_env(
    server_url: &str,
    extra_env: &[(&str, &str)],
    args: &[&str],
) -> (bool, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_vt-cli"));
    cmd.env("VT_SERVER", server_url)
        .env("VT_API_KEY", "test-key");
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let out = cmd
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .expect("failed to spawn vt-cli");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

const LIST_DATASETS_200: &str = r#"{"success":true,"data":[{"id":"ds_1","name":"alpha","scene":1,"labelType":1200,"imageCount":10}],"pagination":{"total":1,"page":1,"pageSize":20}}"#;

#[tokio::test]
async fn dataset_list_json_via_global_flag() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.DatasetService/ListDatasets")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(LIST_DATASETS_200)
        .create_async()
        .await;

    let (ok, stdout, stderr) = run_cli(
        server.url().as_str(),
        &["dataset", "list", "--output", "json"],
    )
    .await;
    assert!(ok, "stderr:\n{stderr}");
    let parsed: serde_json::Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("stdout must be valid JSON: {e}\n{stdout}"));
    assert_eq!(parsed[0]["id"], "ds_1");
    assert_eq!(parsed[0]["name"], "alpha");
}

#[tokio::test]
async fn dataset_list_table_is_default_and_json_via_env() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.DatasetService/ListDatasets")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(LIST_DATASETS_200)
        .create_async()
        .await;

    let (ok, stdout, stderr) = run_cli(server.url().as_str(), &["dataset", "list"]).await;
    assert!(ok, "stderr:\n{stderr}");
    assert!(
        stdout.contains("alpha"),
        "table must render the name: {stdout}"
    );

    let (ok, stdout, _stderr) = run_cli_env(
        server.url().as_str(),
        &[("VT_OUTPUT_FORMAT", "json")],
        &["dataset", "list"],
    )
    .await;
    assert!(ok);
    assert!(
        stdout.trim_start().starts_with('['),
        "env must force json: {stdout}"
    );
}

#[tokio::test]
async fn output_flag_beats_env_for_dataset_list() {
    // `--output table` must win over VT_OUTPUT_FORMAT=json.
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.DatasetService/ListDatasets")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(LIST_DATASETS_200)
        .create_async()
        .await;

    let (ok, stdout, stderr) = run_cli_env(
        server.url().as_str(),
        &[("VT_OUTPUT_FORMAT", "json")],
        &["dataset", "list", "--output", "table"],
    )
    .await;
    assert!(ok, "stderr:\n{stderr}");
    assert!(
        stdout.contains("alpha"),
        "flag must beat env and render the table: {stdout}"
    );
    assert!(
        !stdout.trim_start().starts_with('['),
        "must not be JSON: {stdout}"
    );
}

#[tokio::test]
async fn model_list_json_empty_prints_empty_array() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.ModelService/ListModels")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"data":[],"pagination":{"total":0}}"#)
        .create_async()
        .await;

    let (ok, stdout, stderr) = run_cli(
        server.url().as_str(),
        &["model", "list", "--output", "json"],
    )
    .await;
    assert!(ok, "stderr:\n{stderr}");
    assert_eq!(
        stdout.trim(),
        "[]",
        "empty model list must still print a JSON array: {stdout}"
    );
}

#[tokio::test]
async fn device_list_json_via_global_flag() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.DeviceService/ListDevices")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"data":[{"id":"dev_1","name":"gate","status":"online"}]}"#)
        .create_async()
        .await;

    let (ok, stdout, stderr) = run_cli(
        server.url().as_str(),
        &["device", "list", "--output", "json"],
    )
    .await;
    assert!(ok, "stderr:\n{stderr}");
    let parsed: serde_json::Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("stdout must be valid JSON: {e}\n{stdout}"));
    assert_eq!(parsed[0]["id"], "dev_1");
}

#[tokio::test]
async fn eval_list_json_via_global_flag() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/inference.EvalService/ListEvalJobs")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"jobs":[{"jobId":"job_1","modelId":"m1","status":"done"}]}"#)
        .create_async()
        .await;

    let (ok, stdout, stderr) = run_cli_env(
        server.url().as_str(),
        &[("VT_INFERENCE_SERVER", server.url().as_str())],
        &["eval", "list", "--output", "json"],
    )
    .await;
    assert!(ok, "stderr:\n{stderr}");
    let parsed: serde_json::Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("stdout must be valid JSON: {e}\n{stdout}"));
    assert_eq!(parsed[0]["id"], "job_1");
}

#[tokio::test]
async fn dataset_update_takes_positional_id() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock(
            "POST",
            "/connect/vt.service.v1.DatasetService/UpdateDataset",
        )
        // The dispatch serializes the omitted --description as an explicit
        // null; JsonString equality is strict, so the body must match exactly.
        .match_body(mockito::Matcher::JsonString(
            r#"{"datasetId":"ds_1","name":"renamed","description":null}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"message":"updated"}"#)
        .create_async()
        .await;

    let (ok, _stdout, stderr) = run_cli(
        server.url().as_str(),
        &["dataset", "update", "ds_1", "--name", "renamed"],
    )
    .await;
    assert!(ok, "stderr:\n{stderr}");
    mock.assert_async().await;
}

#[tokio::test]
async fn dataset_version_release_sends_both_ids() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock(
            "POST",
            "/connect/vt.service.v1.DatasetService/ReleaseVersion",
        )
        .match_body(mockito::Matcher::JsonString(
            r#"{"datasetId":"ds_1","versionId":"ver_1"}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"message":"released"}"#)
        .create_async()
        .await;

    let (ok, _stdout, stderr) = run_cli(
        server.url().as_str(),
        &["dataset", "version", "release", "ds_1", "ver_1"],
    )
    .await;
    assert!(ok, "stderr:\n{stderr}");
    mock.assert_async().await;
}

#[tokio::test]
async fn train_start_wait_exits_zero_when_job_completes() {
    let mut server = mockito::Server::new_async().await;
    let start_m = server
        .mock(
            "POST",
            // TrainApi::start calls ModelService/StartTraining (not
            // TrainingService/StartTrainingJob).
            "/connect/vt.service.v1.ModelService/StartTraining",
        )
        .with_status(200)
        .with_header("content-type", "application/json")
        // TrainingJobSubmitResponse serializes job_id as camelCase jobId.
        .with_body(r#"{"success":true,"jobId":"job_1"}"#)
        .create_async()
        .await;
    let status_m = server
        .mock(
            "POST",
            "/connect/vt.service.v1.TrainingService/GetTrainingJob",
        )
        .match_body(mockito::Matcher::JsonString(r#"{"jobId":"job_1"}"#.into()))
        .with_status(200)
        .with_header("content-type", "application/json")
        // TrainingJobData.created_at is int64 epoch seconds; an ISO string
        // would fail the CLI's Option<i64> deserialization.
        .with_body(
            r#"{"success":true,"data":{"id":"job_1","modelVersionId":"v_1",
               "status":"completed","createdAt":1767225600}}"#,
        )
        .create_async()
        .await;

    let (ok, _stdout, stderr) = run_cli(
        server.url().as_str(),
        &[
            "train",
            "start",
            "--model",
            "m_1",
            "--dataset",
            "ds_1",
            "--net-type",
            "25",
            "--wait",
        ],
    )
    .await;
    assert!(ok, "stderr:\n{stderr}");
    assert!(stderr.contains("status=completed"), "{stderr}");
    start_m.assert_async().await;
    status_m.assert_async().await;
}

#[tokio::test]
async fn config_set_get_roundtrip_via_xdg_home() {
    let dir = tempfile::tempdir().unwrap();
    let xdg = dir.path().join("config");
    std::fs::create_dir_all(&xdg).unwrap();
    let xdg_str = xdg.to_str().unwrap().to_string();

    let run = |args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_vt-cli"));
        // Hermetic: strip inherited VT_* env so only the isolated config
        // file under XDG_CONFIG_HOME determines the values under test.
        for var in [
            "VT_SERVER",
            "VT_API_KEY",
            "VT_TOKEN",
            "VT_OUTPUT_FORMAT",
            "VT_INFERENCE_SERVER",
            "VT_INFERENCE_API_KEY",
            "VT_DEFAULT_USER_ID",
            "VT_CACHE_DIR",
            "VT_ROBOFLOW_API_KEY",
            "VT_ROBOFLOW_WORKSPACE",
        ] {
            cmd.env_remove(var);
        }
        cmd.env("XDG_CONFIG_HOME", &xdg_str)
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::null());
        cmd.output()
    };

    let out = run(&["config", "set", "server", "http://cfg-test:1234"])
        .await
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Set a second whitelisted key so `list` can prove secrets are masked.
    let out = run(&["config", "set", "inference-api-key", "vinf-secret"])
        .await
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run(&["config", "get", "server"]).await.unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "http://cfg-test:1234"
    );
    let out = run(&["config", "path"]).await.unwrap();
    let p = String::from_utf8_lossy(&out.stdout);
    assert!(p.contains("vt-cli"), "{p}");
    let out = run(&["config", "list"]).await.unwrap();
    let txt = String::from_utf8_lossy(&out.stdout);
    assert!(txt.contains("server = http://cfg-test:1234"), "{txt}");
    assert!(txt.contains("inference-api-key = ***"), "{txt}");
}

#[tokio::test]
async fn config_set_rejects_credentials() {
    let (ok, _stdout, stderr) = run_cli("", &["config", "set", "token", "secret"]).await;
    assert!(!ok);
    assert!(stderr.contains("auth login"), "{stderr}");
}

#[tokio::test]
async fn config_set_never_persists_env_credentials() {
    use std::process::Stdio;
    let dir = tempfile::tempdir().unwrap();
    let xdg = dir.path().join("config");
    std::fs::create_dir_all(&xdg).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_vt-cli"))
        .env("XDG_CONFIG_HOME", xdg.to_str().unwrap())
        .env("VT_TOKEN", "sekret123")
        // Hermetic: VT_TOKEN is deliberately set; the rest must not leak in.
        .env_remove("VT_SERVER")
        .env_remove("VT_OUTPUT_FORMAT")
        .env_remove("VT_DEFAULT_USER_ID")
        .env_remove("VT_CACHE_DIR")
        .env_remove("VT_ROBOFLOW_API_KEY")
        .env_remove("VT_ROBOFLOW_WORKSPACE")
        .args(["config", "set", "output", "json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let cfg = std::fs::read_to_string(xdg.join("vt-cli/config.yaml")).unwrap_or_default();
    assert!(
        !cfg.contains("sekret123"),
        "env credential must not leak to disk: {cfg}"
    );
    assert!(cfg.contains("format: json"), "{cfg}");
}

#[tokio::test]
async fn auth_status_reports_api_key_from_env() {
    // No mocks: the User probe fails and degrades to a stderr warning while
    // the command still exits 0.
    let server = mockito::Server::new_async().await;
    let dir = tempfile::tempdir().unwrap();
    let xdg = dir.path().join("config");
    std::fs::create_dir_all(&xdg).unwrap();
    let xdg_str = xdg.to_str().unwrap().to_string();

    // Hermetic: strip inherited VT_* env, then set exactly the env under
    // test (env-only api key) and the isolated config home.
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_vt-cli"));
    for var in [
        "VT_SERVER",
        "VT_TOKEN",
        "VT_OUTPUT_FORMAT",
        "VT_INFERENCE_SERVER",
        "VT_INFERENCE_API_KEY",
    ] {
        cmd.env_remove(var);
    }
    let out = cmd
        .env("XDG_CONFIG_HOME", &xdg_str)
        .env("VT_SERVER", server.url().as_str())
        .env("VT_API_KEY", "envkey123")
        .args(["auth", "status"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("Auth: api-key"), "{stdout}");
    assert!(stdout.contains("Config:"), "{stdout}");
}

#[tokio::test]
async fn train_gpu_json_via_global_flag() {
    // Wire facts verified against api/train.rs::get_idle_gpu: the RPC is
    // ModelService/GetIdleGpus (not TrainingService), request is {} and the
    // response rows are {"id":"<string>","name":...,"status":"free|busy"}.
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.ModelService/GetIdleGpus")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"data":[{"id":"0","name":"GPU_0","status":"free"}]}"#)
        .create_async()
        .await;
    let (ok, stdout, stderr) =
        run_cli(server.url().as_str(), &["train", "gpu", "--output", "json"]).await;
    assert!(ok, "stderr:\n{stderr}");
    let parsed: serde_json::Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("stdout must be valid JSON: {e}\n{stdout}"));
    assert!(parsed.is_array(), "{parsed}");
    assert_eq!(parsed[0]["id"], 0);
    assert_eq!(parsed[0]["name"], "GPU_0");
    assert_eq!(parsed[0]["status"], "Free");
}

#[tokio::test]
async fn train_gpu_json_empty_prints_empty_array() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.ModelService/GetIdleGpus")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"data":[]}"#)
        .create_async()
        .await;
    let (ok, stdout, stderr) =
        run_cli(server.url().as_str(), &["train", "gpu", "--output", "json"]).await;
    assert!(ok, "stderr:\n{stderr}");
    assert_eq!(stdout.trim(), "[]", "{stdout}");
}

#[tokio::test]
async fn manpage_renders_roff() {
    let (ok, stdout, stderr) = run_cli("", &["manpage"]).await;
    assert!(ok, "stderr:\n{stderr}");
    assert!(stdout.contains(".TH"), "roff must start with .TH: {stdout}");
    assert!(stdout.contains("vt-cli"), "{stdout}");
}

#[tokio::test]
async fn backend_not_found_exits_5() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.DatasetService/GetDataset")
        .with_status(404)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"not_found","message":"Dataset not found"}"#)
        .create_async()
        .await;
    let code = run_cli_status(server.url().as_str(), &["dataset", "get", "ds_missing"]).await;
    assert_eq!(
        code, 5,
        "backend not-found must exit 5, stderr must say why"
    );
}

#[tokio::test]
async fn validate_api_key_accepts_env_only_key() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.AuthService/GetCurrentUser")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"data":{"user":{"id":"u_1","username":"alice"}}}"#)
        .create_async()
        .await;
    // Empty config dir: the API key must come from VT_API_KEY alone; the
    // server still has to be set (validate_api_key requires one, like `auth status`).
    let dir = tempfile::tempdir().unwrap();
    let xdg = dir.path().join("config");
    std::fs::create_dir_all(&xdg).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_vt-cli"))
        .env("XDG_CONFIG_HOME", xdg.to_str().unwrap())
        .env("VT_SERVER", server.url().as_str())
        .env("VT_API_KEY", "envkey123")
        .args(["auth", "api-key", "validate"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("valid"), "{stdout}");
}

/// Wire facts (verified against cli/src/cli/auth.rs::logout and
/// connect_client.rs::AuthServiceClient::logout): with VT_TOKEN and VT_SERVER
/// set, logout POSTs {}/connect/vt.service.v1.AuthService/Logout with body {}
/// (the only non-RPC branches fire when token or server are absent).
#[tokio::test]
async fn auth_logout_never_persists_env_token() {
    use std::process::Stdio;
    let dir = tempfile::tempdir().unwrap();
    let xdg = dir.path().join("config");
    std::fs::create_dir_all(&xdg).unwrap();
    let mut server = mockito::Server::new_async().await;
    let logout_m = server
        .mock("POST", "/connect/vt.service.v1.AuthService/Logout")
        .match_body(mockito::Matcher::JsonString("{}".into()))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true}"#)
        .create_async()
        .await;

    let out = Command::new(env!("CARGO_BIN_EXE_vt-cli"))
        .env("XDG_CONFIG_HOME", xdg.to_str().unwrap())
        .env("VT_TOKEN", "sekret123")
        .env("VT_SERVER", server.url().as_str())
        .args(["auth", "logout"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Prove the real logout RPC ran (not a local-only logout branch).
    logout_m.assert_async().await;
    let cfg_path = xdg.join("vt-cli/config.yaml");
    if cfg_path.exists() {
        let cfg = std::fs::read_to_string(&cfg_path).unwrap();
        assert!(
            !cfg.contains("sekret123"),
            "env token must not be persisted: {cfg}"
        );
        assert!(
            !cfg.contains("token:"),
            "logout must clear the token: {cfg}"
        );
    }
}

/// Wire facts (verified against cli/src/cli/video.rs Memory arm and
/// api/inference.rs InferenceClient::query_memory): `video memory` POSTs to
/// {inference_base}/inference.VideoUnderstandingService/QueryMemory with a
/// MemoryQueryRequest body, and prints the entries via print_list. With an
/// empty Table response the arm must print a message instead of a header-only
/// table (same gate as train gpu).
#[tokio::test]
async fn video_memory_empty_table_prints_message() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/inference.VideoUnderstandingService/QueryMemory")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"entries":[]}"#)
        .create_async()
        .await;
    let (ok, stdout, stderr) = run_cli_env(
        server.url().as_str(),
        &[("VT_INFERENCE_SERVER", server.url().as_str())],
        &["video", "memory", "s_1", "--event-type", "foo"],
    )
    .await;
    assert!(ok, "stderr:\n{stderr}");
    assert!(
        stdout.trim().is_empty(),
        "table-empty must not print a header-only table: {stdout:?}"
    );
}

async fn mock_empty_plan_list(server: &mut mockito::Server) -> mockito::Mock {
    server
        .mock("POST", "/connect/vt.service.v1.PipelineService/ListPlans")
        .match_body(mockito::Matcher::JsonString(
            r#"{"page":1,"pageSize":20}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"data":[],"pagination":{"total":0}}"#)
        .create_async()
        .await
}

/// The empty-result gate must be format-aware, matching the repo-wide
/// convention (eval/tune/dataset/model/video): a `--output json` consumer must
/// receive `[]`, not zero bytes. A JSON parser run on stdout fails on the
/// normal first-run state otherwise.
#[tokio::test]
async fn pipeline_list_json_empty_prints_empty_array() {
    let mut server = mockito::Server::new_async().await;
    let m = mock_empty_plan_list(&mut server).await;

    let (ok, stdout, stderr) = run_cli(
        server.url().as_str(),
        &["pipeline", "list", "--output", "json"],
    )
    .await;
    assert!(ok, "stderr:\n{stderr}");
    assert_eq!(
        stdout.trim(),
        "[]",
        "empty plan list under --output json must still print a JSON array: {stdout:?}"
    );
    m.assert_async().await;
}

/// Counterpart: a TABLE run keeps the human-facing notice on stderr and still
/// writes nothing to stdout (no header-only table).
#[tokio::test]
async fn pipeline_list_table_empty_prints_message_to_stderr() {
    let mut server = mockito::Server::new_async().await;
    let m = mock_empty_plan_list(&mut server).await;

    let (ok, stdout, stderr) = run_cli(server.url().as_str(), &["pipeline", "list"]).await;
    assert!(ok, "stderr:\n{stderr}");
    assert!(
        stderr.contains("No plans found."),
        "table-empty must explain itself on stderr: {stderr:?}"
    );
    assert!(
        stdout.trim().is_empty(),
        "table-empty must not print a header-only table: {stdout:?}"
    );
    m.assert_async().await;
}
