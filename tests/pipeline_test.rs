//! Request-body and mock-backend tests for the `pipeline` command group.
//!
//! Every connect-rpc request body this group can send is pinned here with an
//! exact `Matcher::JsonString`, because those bodies are the wire contract
//! Task 8's skill is written against. `Matcher::JsonString` is exact parsed-JSON
//! equality: a snake_case key, a dropped field, a field in the wrong slot, or a
//! stray `null` all fail to match, and mockito answers a non-matching request
//! with 501, so the `PipelineApi` call under test errors and the test fails.
//!
//! The `--command` / `actualCommand` asymmetry is deliberate (the user-facing
//! flag is `command`; the stored field says what *actually ran*, as opposed to
//! the `kind`+`params` spec) and is exactly the thing a future refactor would
//! "fix". The FinishStage body below pins it, including that it is not the
//! `auditJson` slot.

use vt_cli::api::connect_client::{ClientConfig, VTClient};
use vt_cli::api::pipeline::PipelineApi;

fn client_for(server: &mockito::Server) -> VTClient {
    VTClient::new(ClientConfig {
        base_url: server.url(),
        token: Some("vt_sk_test".to_string()),
        timeout: 5,
    })
    .unwrap()
}

#[tokio::test]
async fn get_plan_maps_connectrpc_not_found_to_notfound() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/GetPlan")
        .match_body(mockito::Matcher::JsonString(r#"{"planId":"p_x"}"#.into()))
        .with_status(404)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"not_found","message":"Plan not found: p_x"}"#)
        .create_async()
        .await;

    let client = client_for(&server);
    let err = PipelineApi::get(&client, "p_x").await.unwrap_err();
    assert!(matches!(err, vt_cli::error::VtCliError::NotFound(_)));
    mock.assert_async().await;
}

#[tokio::test]
async fn get_plan_returns_the_full_plan_including_the_stage_audit_trail() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/GetPlan")
        .match_body(mockito::Matcher::JsonString(r#"{"planId":"p_1"}"#.into()))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            // Real wire shape: proto3 JSON renders the int64 timestamps as
            // strings, and the backend omits zero-valued fields entirely (the
            // stage here is running, so it has no `finishedAt`).
            r#"{"success":true,"data":{
                 "planId":"p_1","status":"running","requirement":"detect person",
                 "intentJson":"{\"task\":\"detection\"}","probeJson":"{\"sampled\":30}",
                 "reuseJson":"{}","targetsJson":"[]",
                 "stages":[{"stageId":"s1_probe","kind":"video.probe","status":"running",
                            "owner":"agent-7","paramsJson":"{\"range\":\"0-30\"}",
                            "actualCommand":"vt-cli video extract-frames",
                            "error":"raw backend error","startedAt":"1789269298"}],
                 "approvedBy":"1","approvedAt":"1789269249",
                 "lastHeartbeat":"1789269298","stale":false,
                 "createdAt":"1789269249","updatedAt":"1789269298"}}"#,
        )
        .create_async()
        .await;

    let client = client_for(&server);
    let plan = PipelineApi::get(&client, "p_1").await.unwrap();

    assert_eq!(plan.plan_id, "p_1");
    // `get` must carry what the summary drops: the plan spec and, per stage,
    // the lock holder, the params and the recorded command.
    assert_eq!(plan.intent_json, r#"{"task":"detection"}"#);
    assert_eq!(plan.approved_by, "1");
    assert_eq!(plan.stages.len(), 1);
    assert_eq!(plan.stages[0].owner, "agent-7");
    assert_eq!(plan.stages[0].params_json, r#"{"range":"0-30"}"#);
    assert_eq!(plan.stages[0].actual_command, "vt-cli video extract-frames");
    assert_eq!(plan.stages[0].error, "raw backend error");
    // ...and the compact overview is still derivable from it for the header.
    assert_eq!(plan.summary().stage_progress, "0/1");
    mock.assert_async().await;
}

#[tokio::test]
async fn list_plans_reads_pagination_total() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/ListPlans")
        // An absent --status must not be serialized at all.
        .match_body(mockito::Matcher::JsonString(
            r#"{"page":1,"pageSize":20}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            // Same real wire shape as `get`: string-encoded int64 timestamps.
            r#"{"success":true,"data":[
                 {"planId":"p_1","status":"running","requirement":"detect person",
                  "stages":[{"stageId":"s1","kind":"video.probe","status":"done",
                             "startedAt":"1789269298","finishedAt":"1789269350"},
                            {"stageId":"s2","kind":"dataset.ingest","status":"pending"}],
                  "approvedAt":"1789269249","lastHeartbeat":"1789269298",
                  "createdAt":"1789269249","updatedAt":"1789269298"}
               ],"pagination":{"total":7,"page":1,"pageSize":20,"totalPages":1}}"#,
        )
        .create_async()
        .await;

    let client = client_for(&server);
    let (plans, total) = PipelineApi::list(&client, None, 1, 20).await.unwrap();
    assert_eq!(total, 7);
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].stage_progress, "1/2");
    mock.assert_async().await;
}

#[tokio::test]
async fn create_plan_sends_camel_case_and_returns_plan_id() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/CreatePlan")
        // All seven fields are non-optional; every `_json` key is camelCase.
        .match_body(mockito::Matcher::JsonString(
            r#"{"requirement":"检测画面中的男人","sourceJson":"{\"kind\":\"rtsp\"}",
                "intentJson":"{\"task\":\"detect\"}","probeJson":"{}","reuseJson":"{}",
                "targetsJson":"[]","stagesJson":"[{\"stage_id\":\"s1_probe\"}]"}"#
                .into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"planId":"p_new"}"#)
        .create_async()
        .await;

    let client = client_for(&server);
    let plan_id = PipelineApi::create(
        &client,
        "检测画面中的男人",
        r#"{"kind":"rtsp"}"#,
        r#"{"task":"detect"}"#,
        "{}",
        "{}",
        "[]",
        r#"[{"stage_id":"s1_probe"}]"#,
    )
    .await
    .unwrap();
    assert_eq!(plan_id, "p_new");
    mock.assert_async().await;
}

#[tokio::test]
async fn start_stage_omits_absent_owner_instead_of_sending_null() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/StartStage")
        // `owner` is optional: absent must be *omitted*, not `"owner":null`.
        // JsonString equality is strict, so a null here would fail to match.
        .match_body(mockito::Matcher::JsonString(
            r#"{"planId":"p_1","stageId":"s1_probe","force":false}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"data":{"stageId":"s1_probe","status":"running"}}"#)
        .create_async()
        .await;

    let client = client_for(&server);
    let outcome = PipelineApi::start_stage(&client, "p_1", "s1_probe", None, false)
        .await
        .unwrap();
    assert_eq!(outcome.status, "running");
    // A stage that needs no secret gets no `stageSecretsJson` at all; that
    // must read back as empty rather than failing the start.
    assert_eq!(outcome.secrets_json, "");
    mock.assert_async().await;
}

#[tokio::test]
async fn start_stage_decodes_stage_secrets_from_the_wire() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/StartStage")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"success":true,"data":{"stageId":"s3_push","status":"running"},
                 "stageSecretsJson":"{\"device_password\":\"pw12\"}"}"#,
        )
        .create_async()
        .await;

    let client = client_for(&server);
    let outcome = PipelineApi::start_stage(&client, "p_1", "s3_push", None, false)
        .await
        .unwrap();

    // `ConnectStageResponse` has no `rename_all`, so the camelCase wire key is
    // renamed field by field; drop that and the credential silently vanishes
    // instead of erroring. This is the interface T6's playbook depends on.
    assert_eq!(outcome.status, "running");
    assert_eq!(outcome.secrets_json, r#"{"device_password":"pw12"}"#);
    mock.assert_async().await;
}

#[tokio::test]
async fn start_stage_sends_owner_when_present() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/StartStage")
        .match_body(mockito::Matcher::JsonString(
            r#"{"planId":"p_1","stageId":"s1_probe","owner":"agent-7","force":true}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"data":{"stageId":"s1_probe","status":"running"}}"#)
        .create_async()
        .await;

    let client = client_for(&server);
    let outcome = PipelineApi::start_stage(&client, "p_1", "s1_probe", Some("agent-7"), true)
        .await
        .unwrap();
    assert_eq!(outcome.status, "running");
    mock.assert_async().await;
}

#[tokio::test]
async fn finish_stage_sends_actual_command_not_command_in_the_audit_slot() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/FinishStage")
        // Four distinct payloads, one per JSON slot, so a future refactor that
        // swapped the `actual_command` and `audit_json` parameters would
        // produce a different body here and fail. The flag is `command`; the
        // stored field is `actualCommand`; `auditJson` is a separate slot.
        .match_body(mockito::Matcher::JsonString(
            r#"{"planId":"p_1","stageId":"s1_probe","status":"done",
                "artifactsJson":"{\"dataSetId\":\"ds_1\"}",
                "actualCommand":"vt-cli infer --model m_1",
                "auditJson":"{\"excerpt\":\"ok\"}",
                "gateResultJson":"{\"pass\":true}",
                "error":"raw backend error"}"#
                .into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"data":{"stageId":"s1_probe","status":"done"}}"#)
        .create_async()
        .await;

    let client = client_for(&server);
    let new_status = PipelineApi::finish_stage(
        &client,
        "p_1",
        "s1_probe",
        "done",
        Some(r#"{"dataSetId":"ds_1"}"#),
        Some("vt-cli infer --model m_1"),
        Some(r#"{"excerpt":"ok"}"#),
        Some(r#"{"pass":true}"#),
        Some("raw backend error"),
    )
    .await
    .unwrap();
    assert_eq!(new_status, "done");
    mock.assert_async().await;
}

#[tokio::test]
async fn finish_stage_omits_every_absent_optional_field() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/FinishStage")
        // The minimal legal call (e.g. `--status skipped`) must send only the
        // three required scalars — no nulls for the five optional slots.
        .match_body(mockito::Matcher::JsonString(
            r#"{"planId":"p_1","stageId":"s2_ingest","status":"skipped"}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"data":{"stageId":"s2_ingest","status":"skipped"}}"#)
        .create_async()
        .await;

    let client = client_for(&server);
    let new_status = PipelineApi::finish_stage(
        &client,
        "p_1",
        "s2_ingest",
        "skipped",
        None,
        None,
        None,
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(new_status, "skipped");
    mock.assert_async().await;
}

#[tokio::test]
async fn approve_plan_sends_plan_id() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/ApprovePlan")
        .match_body(mockito::Matcher::JsonString(r#"{"planId":"p_1"}"#.into()))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"message":"approved"}"#)
        .create_async()
        .await;

    let client = client_for(&server);
    PipelineApi::approve(&client, "p_1").await.unwrap();
    mock.assert_async().await;
}

// --- proto3 JSON: int64 timestamps arrive as *strings* -----------------------
//
// connectrpc-python follows the proto3 JSON mapping, where int64/uint64/sint64
// are encoded as JSON *strings* (to preserve precision past 2^53). So the real
// `GetPlan` body says `"createdAt":"1789269249"`, not `"createdAt":1789269249`.
//
// A fixture that merely *omits* the timestamps proves nothing: every timestamp
// field carries `#[serde(default)]`, so the omission decodes happily and three
// green reviews saw nothing wrong while four of seven subcommands were broken
// against the deployed backend. The fixtures below use the shape the backend
// actually sends.
//
// `finished_at` is omitted from a still-running stage's body (the backend
// omits zero-valued fields), so `default` has to stay alongside the flex
// deserializer: it is not one or the other.

#[test]
fn plan_decodes_int64_timestamps_encoded_as_strings() {
    // Verbatim shape captured from the deployed backend's GetPlan response.
    let wire = r#"{"planId":"p_1","status":"running","requirement":"detect person",
                   "targetsJson":"[]",
                   "stages":[{"stageId":"s1_probe","kind":"video.probe",
                              "status":"running","startedAt":"1789269298"}],
                   "approvedBy":"1","approvedAt":"1789269249",
                   "lastHeartbeat":"1789269298","createdAt":"1789269249",
                   "updatedAt":"1789269298"}"#;

    let plan: vt_cli::api::pipeline::Plan =
        serde_json::from_str(wire).expect("string-encoded int64 must decode");

    assert_eq!(plan.approved_at, 1789269249);
    assert_eq!(plan.last_heartbeat, 1789269298);
    assert_eq!(plan.created_at, 1789269249);
    assert_eq!(plan.updated_at, 1789269298);
    assert_eq!(plan.stages[0].started_at, 1789269298);
    // The absent `finishedAt` still falls back to the `default`.
    assert_eq!(plan.stages[0].finished_at, 0);
}

#[test]
fn plan_stage_decodes_int64_timestamps_encoded_as_strings() {
    let wire = r#"{"stageId":"s1_probe","kind":"video.probe","status":"done",
                   "startedAt":"1789269298","finishedAt":"1789269350"}"#;

    let stage: vt_cli::api::pipeline::PlanStage =
        serde_json::from_str(wire).expect("string-encoded int64 must decode");

    assert_eq!(stage.started_at, 1789269298);
    assert_eq!(stage.finished_at, 1789269350);
}

#[test]
fn plan_still_decodes_bare_numeric_int64_timestamps() {
    // Backward compatibility: a numeric encoding (other gateways, stored
    // fixtures) must keep working — the fix widens the accepted set rather
    // than swapping one failure for another.
    let wire = r#"{"planId":"p_1","createdAt":1789269249,"updatedAt":1789269298}"#;

    let plan: vt_cli::api::pipeline::Plan =
        serde_json::from_str(wire).expect("bare numeric int64 must still decode");

    assert_eq!(plan.created_at, 1789269249);
    assert_eq!(plan.updated_at, 1789269298);
}

#[tokio::test]
async fn get_plan_decodes_string_encoded_timestamps() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/GetPlan")
        .match_body(mockito::Matcher::JsonString(r#"{"planId":"p_1"}"#.into()))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"success":true,"data":{"planId":"p_1","status":"running",
                 "requirement":"detect person","targetsJson":"[]",
                 "stages":[{"stageId":"s1_probe","kind":"video.probe",
                            "status":"running","startedAt":"1789269298"}],
                 "approvedBy":"1","approvedAt":"1789269249",
                 "lastHeartbeat":"1789269298","createdAt":"1789269249",
                 "updatedAt":"1789269298"}}"#,
        )
        .create_async()
        .await;

    let client = client_for(&server);
    let plan = PipelineApi::get(&client, "p_1").await.unwrap();

    assert_eq!(plan.plan_id, "p_1");
    assert_eq!(plan.approved_at, 1789269249);
    assert_eq!(plan.last_heartbeat, 1789269298);
    assert_eq!(plan.created_at, 1789269249);
    assert_eq!(plan.updated_at, 1789269298);
    assert_eq!(plan.stages[0].started_at, 1789269298);
    mock.assert_async().await;
}

#[tokio::test]
async fn list_plans_decodes_string_encoded_timestamps() {
    // `list` failed only when the store was non-empty, which is why it looked
    // healthy: an empty collection never decodes a `Plan` at all.
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/ListPlans")
        .match_body(mockito::Matcher::JsonString(
            r#"{"page":1,"pageSize":20}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"success":true,"data":[
                 {"planId":"p_1","status":"running","requirement":"detect person",
                  "stages":[{"stageId":"s1","kind":"video.probe","status":"done",
                             "startedAt":"1789269298","finishedAt":"1789269350"}],
                  "approvedAt":"1789269249","lastHeartbeat":"1789269298",
                  "createdAt":"1789269249","updatedAt":"1789269298"}
               ],"pagination":{"total":1,"page":1,"pageSize":20,"totalPages":1}}"#,
        )
        .create_async()
        .await;

    let client = client_for(&server);
    let (plans, total) = PipelineApi::list(&client, None, 1, 20).await.unwrap();

    assert_eq!(total, 1);
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].plan_id, "p_1");
    mock.assert_async().await;
}

#[tokio::test]
async fn start_stage_decodes_string_encoded_timestamps() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/StartStage")
        .match_body(mockito::Matcher::JsonString(
            r#"{"planId":"p_1","stageId":"s1_probe","force":false}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"success":true,"data":{"stageId":"s1_probe","status":"running",
                 "startedAt":"1789269298"}}"#,
        )
        .create_async()
        .await;

    let client = client_for(&server);
    let outcome = PipelineApi::start_stage(&client, "p_1", "s1_probe", None, false)
        .await
        .unwrap();

    assert_eq!(outcome.status, "running");
    mock.assert_async().await;
}

#[tokio::test]
async fn finish_stage_decodes_string_encoded_timestamps() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/FinishStage")
        .match_body(mockito::Matcher::JsonString(
            r#"{"planId":"p_1","stageId":"s1_probe","status":"done"}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"success":true,"data":{"stageId":"s1_probe","status":"done",
                 "startedAt":"1789269298","finishedAt":"1789269350"}}"#,
        )
        .create_async()
        .await;

    let client = client_for(&server);
    let status = PipelineApi::finish_stage(
        &client, "p_1", "s1_probe", "done", None, None, None, None, None,
    )
    .await
    .unwrap();

    assert_eq!(status, "done");
    mock.assert_async().await;
}

#[tokio::test]
async fn heartbeat_sends_plan_id() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.PipelineService/Heartbeat")
        .match_body(mockito::Matcher::JsonString(r#"{"planId":"p_1"}"#.into()))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"message":"ok"}"#)
        .create_async()
        .await;

    let client = client_for(&server);
    PipelineApi::heartbeat(&client, "p_1").await.unwrap();
    mock.assert_async().await;
}
