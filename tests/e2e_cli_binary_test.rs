use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use tokio::time::timeout;

pub struct CliRunner {
    bin: &'static str,
    server_url: String,
    infer_url: String,
    api_key: String,
}

pub struct E2eOutcome {
    pub status: std::process::ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

impl CliRunner {
    pub fn new(server_url: &str, infer_url: &str, api_key: &str) -> Self {
        Self {
            bin: env!("CARGO_BIN_EXE_vt-cli"),
            server_url: server_url.to_string(),
            infer_url: infer_url.to_string(),
            api_key: api_key.to_string(),
        }
    }

    pub async fn run(&self, args: &[&str]) -> E2eOutcome {
        let mut cmd = Command::new(self.bin);
        cmd.env("VT_SERVER", &self.server_url)
            .env("VT_INFERENCE_SERVER", &self.infer_url)
            .env("VT_API_KEY", &self.api_key)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let out = timeout(Duration::from_secs(60), cmd.output())
            .await
            .expect("vt-cli timed out")
            .expect("failed to spawn vt-cli");
        E2eOutcome {
            status: out.status,
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    pub async fn assert_ok(&self, args: &[&str]) -> String {
        let o = self.run(args).await;
        assert!(
            o.status.success(),
            "FAILED: vt {} -> {:?}\nstdout:\n{}\nstderr:\n{}",
            args.join(" "),
            o.status,
            o.stdout,
            o.stderr
        );
        o.stdout
    }
}

#[tokio::test]
#[ignore]
async fn cli_binary_version() {
    let runner = CliRunner::new("http://localhost:23027", "http://localhost:23047", "");
    let o = runner.run(&["--version"]).await;
    assert!(o.status.success());
    assert!(o.stdout.contains("vt-cli"));
}

// ─────────────────────────────────────────────────────────────────────────────
// Task 5.2 — Coverage-matrix E2E tests.
//
// All tests are #[ignore]-marked: they never run under plain `cargo test`.
// Run them against a live stack with:
//   cargo test -p vt-cli --test e2e_cli_binary_test -- --ignored --test-threads=1
// (backend on localhost:23027, inference on localhost:23047).
//
// Prerequisites assumed by the live stack:
//   - Backend admin user `admin` / password `123456`.
//   - Inference server with the local detection model `v11-n-det` loadable
//     from /home/joshua/ws/vt/vt_be/inference/models/v11-n-det.
//   - ffmpeg installed on the host (used to synthesize small test videos).
//   - For eval/tune/metrics rows: at least one existing job on the server.
//   - For clip/sam/ocr/video rows: the inference server's CLIP/SAM/OCR and
//     video-understanding backends are configured.
// ─────────────────────────────────────────────────────────────────────────────

const SERVER_URL: &str = "http://localhost:23027";
const INFER_URL: &str = "http://localhost:23047";
const BUS_IMAGE: &str = "/home/joshua/ws/vt/vt_be/tests/e2e/test_images/existing/bus.jpg";
const MODEL_ID: &str = "v11-n-det";
const MODEL_DIR: &str = "/home/joshua/ws/vt/vt_be/inference/models/v11-n-det";
const MODEL_ZOO_URL: &str = "https://vos.viitrix.cn/model-zoo/yolo/v11-n-det.onnx";

/// A fresh, unauthenticated runner (empty api key).
fn runner() -> CliRunner {
    CliRunner::new(SERVER_URL, INFER_URL, "")
}

/// Login as the backend admin and return a runner authenticated for
/// vt-server (P4) commands.
///
/// `vt auth login` persists the login token to the CLI config file. The
/// returned runner surfaces that token through `VT_API_KEY` so that
/// `Settings::get_token()` (which checks the env var before the config token)
/// actually uses it — otherwise the empty `VT_API_KEY` the runner normally
/// sets would shadow the logged-in token and every P4 call would go out
/// unauthenticated.
async fn authed_runner() -> CliRunner {
    let runner = runner();
    let o = runner
        .run(&["auth", "login", "--user", "admin", "--password", "123456"])
        .await;
    assert!(o.status.success(), "login failed: {}", o.stderr);
    let settings = vt_cli::config::Settings::new().unwrap_or_default();
    let token = settings
        .api_key
        .clone()
        .or(settings.token)
        .unwrap_or_default();
    assert!(
        !token.is_empty(),
        "login did not persist an api_key/token to the CLI config"
    );
    CliRunner::new(SERVER_URL, INFER_URL, &token)
}

/// Combined stdout+stderr, for assertions that need progress lines on stderr.
fn combined(o: &E2eOutcome) -> String {
    format!("{}\n{}", o.stdout, o.stderr)
}

/// First whitespace-token of the first non-empty output line. Used to recover
/// a job/stream id from `list` / `create` output.
fn first_token(output: &str) -> Option<String> {
    output
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.split_whitespace().next().unwrap().to_string())
}

/// Synthesize a 1s test video with ffmpeg (same technique the inference
/// stream e2e suite uses). Returns an error if ffmpeg is unavailable.
fn generate_test_video(path: &str) -> std::io::Result<()> {
    let output = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1:size=640x480:rate=5",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-an",
            path,
        ])
        .output()?;
    if !output.status.success() {
        return Err(std::io::Error::other(format!(
            "ffmpeg failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok(())
}

fn temp_video_path(prefix: &str) -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    std::env::temp_dir()
        .join(format!("vt_e2e_{}_{}_{}.mp4", prefix, ts, n))
        .to_string_lossy()
        .into_owned()
}

/// Generate a unique test video and return its path.
async fn video_for_test(prefix: &str) -> String {
    let p = temp_video_path(prefix);
    generate_test_video(&p).expect("failed to generate test video — is ffmpeg installed?");
    p
}

/// Best-effort load of the local detection model onto the inference server.
/// `vt model load` exits 0 even when the model is already loaded, so this is
/// a safe prerequisite for the inference-plane tests.
async fn load_detection_model(runner: &CliRunner) {
    runner
        .assert_ok(&["model", "load", "--path", MODEL_DIR])
        .await;
}

/// Minimal RFC-4648 base64 encoder (avoids pulling a base64 dev-dependency
/// into the integration-test crate). Only used for the workflow test's image
/// input.
fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

// ════════════════════════════════════════════════════════════════════════════
// P1 — Inference plane
// ════════════════════════════════════════════════════════════════════════════

#[tokio::test]
#[ignore]
async fn e2e_infer_run() {
    let runner = runner();
    load_detection_model(&runner).await;
    let o = runner
        .run(&["infer", "run", MODEL_ID, "--image", BUS_IMAGE])
        .await;
    assert!(o.status.success(), "infer run failed: {}", combined(&o));
    assert!(
        combined(&o).contains("Inference complete"),
        "expected 'Inference complete' in output, got: {}",
        combined(&o)
    );
}

#[tokio::test]
#[ignore]
async fn e2e_model_load_url() {
    let runner = runner();
    let o = runner
        .run(&[
            "model",
            "load-url",
            MODEL_ZOO_URL,
            "--model-id",
            "e2e-url-model",
        ])
        .await;
    assert!(
        o.status.success(),
        "model load-url failed (is {} reachable from the inference server?): {}",
        MODEL_ZOO_URL,
        combined(&o)
    );
    assert!(
        combined(&o).contains("Status:"),
        "expected model status output, got: {}",
        combined(&o)
    );
}

#[tokio::test]
#[ignore]
async fn e2e_model_load_path() {
    let runner = runner();
    let o = runner.run(&["model", "load", "--path", MODEL_DIR]).await;
    assert!(o.status.success(), "model load failed: {}", combined(&o));
    // The model must be visible/ready on the inference server afterwards.
    let s = runner.assert_ok(&["model", "status", MODEL_ID]).await;
    assert!(
        s.contains("Status:"),
        "expected status output for {}, got: {}",
        MODEL_ID,
        s
    );
}

#[tokio::test]
#[ignore]
async fn e2e_eval_download() {
    let runner = runner();
    // Recover a live eval job id from `eval list` instead of hardcoding one.
    let list = runner.assert_ok(&["eval", "list"]).await;
    let job_id = first_token(&list)
        .expect("no evaluation jobs on the server — start one before running this test");
    let out_path = std::env::temp_dir().join(format!("vt_e2e_eval_{}.json", job_id));
    runner
        .assert_ok(&[
            "eval",
            "download",
            &job_id,
            "summary.json",
            "--out",
            &out_path.to_string_lossy(),
        ])
        .await;
    let meta = std::fs::metadata(&out_path)
        .expect("eval download claimed success but no output file was written");
    assert!(meta.len() > 0, "downloaded eval file is empty");
}

#[tokio::test]
#[ignore]
async fn e2e_tune_strategy() {
    let runner = runner();
    // Recover a live tuning job id from `tune list`.
    let list = runner.assert_ok(&["tune", "list"]).await;
    let job_id = first_token(&list)
        .expect("no tuning jobs on the server — start one before running this test");
    runner.assert_ok(&["tune", "strategy", &job_id]).await;
}

#[tokio::test]
#[ignore]
async fn e2e_stream_roundtrip() {
    // The real `vt stream subscribe` blocks until the peer unsubscribes or the
    // stream closes, so this test covers the stream plane with the non-blocking
    // create → get → delete lifecycle instead.
    let runner = runner();
    load_detection_model(&runner).await;
    let video = video_for_test("stream").await;
    let created = runner
        .assert_ok(&["stream", "create", &video, "--model", MODEL_ID])
        .await;
    let stream_id = first_token(&created).expect("stream create did not print a stream id");
    runner.assert_ok(&["stream", "get", &stream_id]).await;
    runner.assert_ok(&["stream", "delete", &stream_id]).await;
}

#[tokio::test]
#[ignore]
async fn e2e_workflow_execute() {
    let runner = runner();
    load_detection_model(&runner).await;
    let image = tokio::fs::read(BUS_IMAGE)
        .await
        .expect("bus.jpg fixture missing");
    let b64 = base64_encode(&image);
    let def = format!(
        r#"{{"steps":[{{"id":"s1","block_type":"yolo_detect","inputs":{{"image":"$image","model_id":"{}"}},"outputs":["detections","count"]}}]}}"#,
        MODEL_ID
    );
    let def_path = std::env::temp_dir().join("vt_e2e_workflow.json");
    std::fs::write(&def_path, def).expect("failed to write workflow definition");
    let o = runner
        .run(&[
            "workflow",
            "execute",
            &def_path.to_string_lossy(),
            "-i",
            &format!("image={}", b64),
            "-i",
            &format!("model_id={}", MODEL_ID),
        ])
        .await;
    assert!(
        o.status.success(),
        "workflow execute failed: {}",
        combined(&o)
    );
    assert!(
        o.stdout.contains("workflow_id:"),
        "expected 'workflow_id:' in output, got: {}",
        o.stdout
    );
}

// ════════════════════════════════════════════════════════════════════════════
// P2 — Vision inference (clip / sam / ocr)
// ════════════════════════════════════════════════════════════════════════════

#[tokio::test]
#[ignore]
async fn e2e_clip_compare() {
    let runner = runner();
    let out = runner
        .assert_ok(&["clip", "compare", "--image", BUS_IMAGE, "--text", "a dog"])
        .await;
    assert!(
        out.contains("similarity"),
        "expected similarity output, got: {}",
        out
    );
}

#[tokio::test]
#[ignore]
async fn e2e_sam_segment() {
    let runner = runner();
    runner
        .assert_ok(&["sam", "segment", BUS_IMAGE, "--points", "100,100:0"])
        .await;
}

#[tokio::test]
#[ignore]
async fn e2e_ocr_recognize() {
    let runner = runner();
    runner.assert_ok(&["ocr", "recognize", BUS_IMAGE]).await;
}

// ════════════════════════════════════════════════════════════════════════════
// P3 — Video understanding
// ════════════════════════════════════════════════════════════════════════════

#[tokio::test]
#[ignore]
async fn e2e_video_ask() {
    // Requires a vision-understanding backend (e.g. minicpmv) configured on the
    // inference server.
    let runner = runner();
    let video = video_for_test("ask").await;
    runner
        .assert_ok(&["video", "ask", &video, "what objects are visible?"])
        .await;
}

#[tokio::test]
#[ignore]
async fn e2e_video_summarize() {
    let runner = runner();
    let video = video_for_test("summarize").await;
    runner.assert_ok(&["video", "summarize", &video]).await;
}

#[tokio::test]
#[ignore]
async fn e2e_video_memory() {
    // Querying memory for a stream with no recorded events returns an empty
    // list (exit 0), so this covers the command wiring without requiring a
    // stream to have produced events.
    let runner = runner();
    runner
        .assert_ok(&["video", "memory", "e2e-memory-stream", "--start-ms", "0"])
        .await;
}

// ════════════════════════════════════════════════════════════════════════════
// P4 — vt-server admin commands (authenticated)
// ════════════════════════════════════════════════════════════════════════════

#[tokio::test]
#[ignore]
async fn e2e_auth_api_key_list() {
    let runner = authed_runner().await;
    runner.assert_ok(&["auth", "api-key", "list"]).await;
}

#[tokio::test]
#[ignore]
async fn e2e_device_list() {
    let runner = authed_runner().await;
    runner.assert_ok(&["device", "list"]).await;
}

#[tokio::test]
#[ignore]
async fn e2e_metrics_get() {
    // `metrics get` takes a positional job_id; recover a live one from
    // `train list` instead of hardcoding (the backend job ids are server-generated).
    let runner = authed_runner().await;
    let list = runner.assert_ok(&["train", "list"]).await;
    let job_id = first_token(&list)
        .expect("no training jobs on the server — start one before running this test");
    runner.assert_ok(&["metrics", "get", &job_id]).await;
}

#[tokio::test]
#[ignore]
async fn e2e_train_list() {
    let runner = authed_runner().await;
    runner.assert_ok(&["train", "list"]).await;
}

#[tokio::test]
#[ignore]
async fn e2e_model_pretrained() {
    let runner = authed_runner().await;
    runner.assert_ok(&["model", "pretrained"]).await;
}

// ════════════════════════════════════════════════════════════════════════════
// Negative cases — non-zero exit + non-empty stderr
// ════════════════════════════════════════════════════════════════════════════

#[tokio::test]
#[ignore]
async fn e2e_neg_unknown_model() {
    let runner = runner();
    let o = runner
        .run(&["infer", "run", "no-such-model-xyz", "--image", BUS_IMAGE])
        .await;
    assert!(
        !o.status.success(),
        "expected non-zero exit for unknown model"
    );
    assert!(!o.stderr.is_empty(), "expected an error message on stderr");
}

#[tokio::test]
#[ignore]
async fn e2e_neg_missing_stream() {
    let runner = runner();
    let o = runner
        .run(&["stream", "get", "stream-does-not-exist-0000"])
        .await;
    assert!(
        !o.status.success(),
        "expected non-zero exit for missing stream"
    );
    assert!(!o.stderr.is_empty(), "expected an error message on stderr");
}

#[tokio::test]
#[ignore]
async fn e2e_neg_unauthenticated() {
    // Fresh runner with empty VT_API_KEY — the backend must reject the call.
    let runner = runner();
    let o = runner.run(&["model", "list"]).await;
    assert!(
        !o.status.success(),
        "expected non-zero exit for unauthenticated call"
    );
    assert!(
        !o.stderr.is_empty(),
        "expected an auth error message on stderr"
    );
}

#[tokio::test]
#[ignore]
async fn e2e_neg_video_memory_exclusive() {
    // Client-side validation: `video memory` requires exactly one of
    // --start-ms / --event-type / --track-id. This fails before any server call.
    let runner = runner();
    let o = runner
        .run(&["video", "memory", "s", "--start-ms", "0", "--track-id", "1"])
        .await;
    assert!(
        !o.status.success(),
        "expected non-zero exit for conflicting memory filters"
    );
    let err = combined(&o);
    assert!(
        err.contains("provide exactly one of"),
        "expected 'provide exactly one of' error, got: {}",
        err
    );
}
