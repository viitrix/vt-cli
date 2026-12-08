# vt-cli Batch 4 (closeout): Exit-Code Correctness, Credential Hygiene, Completion Hardening — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Close out every deferred finding from Batches 1–3 that survives triage: connect-rpc "not found" mapped to exit 5, file-scoped credential writes (no env leakage anywhere), a tool-specific completion env var, `--wait` resilience against transient fetch errors, and the small cosmetic debts.

**Architecture:** Five independent fix layers + docs: (F) `unary_call` maps ConnectRPC `not_found`/HTTP 404 to `VtCliError::NotFound` (exit 5) and `validate_api_key` resolves credentials config-or-env; (C) `Settings` mutators switch from whole-struct `save()` to a file-scoped YAML mutation helper (the credential-leak class eliminated at every write path, with `auth login/logout/api-key use` refactored onto it); (A) `COMPLETE_ENV_VAR` → `VT_CLI_COMPLETE` plus the remaining completion tests/cosmetics; (W) `wait_for_terminal` retries transient fetch errors until the deadline instead of aborting; (X) cosmetic closeout (video-memory empty table, manpage EPIPE). Batch-3's `config set` file-scoped logic is refactored onto the same shared helper without behavior change.

**Tech Stack:** Rust, clap 4, clap_complete 4.6, clap_mangen, serde_yaml, tokio, mockito.

**Spec:** No new spec — this batch implements the triaged deferrals recorded in the Batch 1–3 ledgers and final reviews. The Batch 1–3 spec (`cli/docs/superpowers/specs/2026-09-05-cli-best-practices-design.md`) remains the behavioral authority where applicable.

## Global Constraints

- Crate is fmt-clean and clippy-`-D warnings`-clean — every task gates on `cargo clippy --all-targets -- -D warnings && cargo fmt --check`.
- Tests run under plain `cargo test` (mockito-backed, hermetic `XDG_CONFIG_HOME` homes; harness pins `.stdin(Stdio::null())`).
- Data → stdout; progress/status/logs → stderr. Completion mode: zero stderr, candidates on stdout, exit 0.
- Breaking changes are CHANGELOG-documented: completion env var `COMPLETE` → `VT_CLI_COMPLETE`; connect-rpc not-found exit 4 → 5.
- Working directory for cargo: `cli/` (workspace member; root `Cargo.lock` is the effective lock).
- Commit messages exactly as specified per task; no attribution lines.

## Standing rulings (carried + new)

1. All subagents run on the alpha model (user instruction, Batches 1–3).
2. Deliberately NOT in Batch 4 (decided, will not re-litigate): `--watch` exiting on terminal state (spec §G says Ctrl-C only); `config get inference-api-key` plaintext output (standard for a get command; `list` masks); completer word-recovery pathological cases (documented simplification); zsh fpath compinit timing (untestable here, README hedges).
3. The Batch 3 `config.rs` file-scoped logic is behaviorally frozen — Task 2's shared helper refactor must keep its tests (`config_set_never_persists_env_credentials`, roundtrip) green byte-for-byte.

---

### Task 1 (F): exit-code correctness

**Files:**
- Modify: `cli/src/api/connect_client.rs` (`unary_call` error path; `ConnectRpcError.code` is currently `#[allow(dead_code)]`)
- Modify: `cli/src/cli/auth.rs` (`validate_api_key` one line)
- Modify: `cli/README.md` (exit-code section: drop the connect-rpc nuance), `cli/CHANGELOG.md`
- Modify: `cli/tests/connectrpc_test.rs`, `cli/tests/cli_binary_mock_test.rs` (append)

**Interfaces:**
- Produces: backend "not found" responses exit **5**. `unary_call`: JSON error body with connect code `not_found` → `VtCliError::NotFound(message)`; HTTP 404 without a parseable ConnectRPC body → `VtCliError::NotFound(format!("HTTP 404: {body}"))`. Other codes unchanged (`ConnectRpc(message)`).

- [ ] **Step 1: Write the failing tests**

Append to `cli/tests/connectrpc_test.rs` (mockito pattern already in the file):

```rust
#[tokio::test]
async fn unary_call_maps_connectrpc_not_found_to_notfound() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.ModelService/ListModels")
        .with_status(404)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"not_found","message":"Dataset not found"}"#)
        .create_async()
        .await;
    let client = VTClient::new(ClientConfig { base_url: server.url(), token: None, timeout: 30 }).unwrap();
    let err: VtCliError = client
        .unary_call::<_, serde_json::Value>("vt.service.v1.ModelService", "ListModels", &serde_json::json!({}))
        .await
        .unwrap_err();
    assert!(matches!(err, VtCliError::NotFound(_)), "{err}");
    assert!(err.to_string().contains("Dataset not found"));
    mock.assert_async().await;
}

#[tokio::test]
async fn unary_call_maps_http404_without_body_to_notfound() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("POST", "/connect/vt.service.v1.ModelService/ListModels")
        .with_status(404)
        .with_header("content-type", "text/plain")
        .with_body("nope")
        .create_async()
        .await;
    let client = VTClient::new(ClientConfig { base_url: server.url(), token: None, timeout: 30 }).unwrap();
    let err: VtCliError = client
        .unary_call::<_, serde_json::Value>("vt.service.v1.ModelService", "ListModels", &serde_json::json!({}))
        .await
        .unwrap_err();
    assert!(matches!(err, VtCliError::NotFound(_)), "{err}");
}
```

(`use crate::error::VtCliError;` — add the import if the file lacks it; vt_cli crate path `vt_cli::error::VtCliError`.)

Append to `cli/tests/cli_binary_mock_test.rs`:

```rust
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
    assert_eq!(code, 5, "backend not-found must exit 5, stderr must say why");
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
    let dir = tempfile::tempdir().unwrap();
    let xdg = dir.path().join("config");
    std::fs::create_dir_all(&xdg).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_vt-cli"))
        .env("XDG_CONFIG_HOME", xdg.to_str().unwrap())
        .env("VT_API_KEY", "envkey123")
        .env_remove("VT_SERVER")
        .args(["auth", "api-key", "validate"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("valid"), "{stdout}");
}
```

- [ ] **Step 2: Run to verify they fail**

Run: `cd cli && cargo test --test connectrpc_test unary_call_maps --test cli_binary_mock_test backend_not_found validate_api_key`
Expected: FAIL — errors come back as `ConnectRpc`/exit 4; "No API key configured." on env-only key.

- [ ] **Step 3: Implement**

In `cli/src/api/connect_client.rs`:

1. Remove `#[allow(dead_code)]` from `ConnectRpcError.code` (now read).
2. In `unary_call`'s error branch:

```rust
            if let Ok(err) = serde_json::from_str::<ConnectRpcError>(&body) {
                if err.code == "not_found" {
                    return Err(VtCliError::NotFound(err.message));
                }
                return Err(VtCliError::ConnectRpc(err.message));
            }
            if status == reqwest::StatusCode::NOT_FOUND {
                return Err(VtCliError::NotFound(format!("HTTP 404: {body}")));
            }
            return Err(VtCliError::Api(format!("HTTP {}: {}", status, body)));
```

In `cli/src/cli/auth.rs` `validate_api_key`: replace `settings.has_api_key()` with `settings.get_api_key().is_some()` and use `settings.get_api_key().unwrap()` as already done below it (same pattern `auth status` shipped).

- [ ] **Step 4: Run tests + gates**

Run: `cd cli && cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: all pass; gates clean. Watch for existing tests that asserted exit 4 / ConnectRpc on 404 bodies — the connectrpc suite's existing 401 test must stay green (code `unauthenticated` → still ConnectRpc).

- [ ] **Step 5: Docs + commit**

README exit-code section: remove/replace the connect-rpc-not-found nuance with "backend not-found responses exit 5". CHANGELOG under "Unreleased" add:

```markdown
### Changed (Batch 4)
- Backend "not found" responses now exit **5** (previously 4, network class).
```

```bash
git add cli/src/api/connect_client.rs cli/src/cli/auth.rs cli/README.md cli/CHANGELOG.md cli/tests/connectrpc_test.rs cli/tests/cli_binary_mock_test.rs
git commit -m "fix: map backend not-found to exit 5 and env-aware validate"
```

---

### Task 2 (C): file-scoped credential writes

**Files:**
- Modify: `cli/src/config/settings.rs` (new `mutate_config_file` helper; all six mutators + `default_user_id` write path refactored)
- Modify: `cli/src/cli/auth.rs` (login flow: one file-scoped mutation for server/token/default_user_id)
- Modify: `cli/src/cli/config.rs` (refactor `Set` arm's file logic onto the shared helper — behavior frozen)
- Modify: `cli/tests/cli_binary_mock_test.rs` (append regression tests)

**Interfaces:**
- Produces: `pub(crate) fn mutate_config_file(edit: impl FnOnce(&mut serde_yaml::Value)) -> Result<()>` in `settings.rs` — load the config file YAML (missing/empty → empty mapping), apply `edit` to the mapping, write back. **The merged `Settings` struct is never serialized again anywhere.**
- Behavior contract: `config set` keeps its Batch 3 behavior exactly (Task 3 fix-wave tests stay green); `auth login` persists exactly `server`, `token`, `default_user_id`; `auth logout` removes `token`/`api_key` from the file without writing anything env-sourced; `auth api-key use` persists exactly `api_key`.

- [ ] **Step 1: Write the failing tests**

Append to `cli/tests/cli_binary_mock_test.rs`:

```rust
#[tokio::test]
async fn auth_logout_never_persists_env_token() {
    use std::process::Stdio;
    let dir = tempfile::tempdir().unwrap();
    let xdg = dir.path().join("config");
    std::fs::create_dir_all(&xdg).unwrap();
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.AuthService/Logout")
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
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let cfg_path = xdg.join("vt-cli/config.yaml");
    if cfg_path.exists() {
        let cfg = std::fs::read_to_string(&cfg_path).unwrap();
        assert!(!cfg.contains("sekret123"), "env token must not be persisted: {cfg}");
        assert!(!cfg.contains("token:"), "logout must clear the token: {cfg}");
    }
}
```

NOTE: verify the real logout RPC path from `cli/src/cli/auth.rs::logout` (it calls `client.auth().logout(&json!({}))` — service string per `connect_client.rs::AuthServiceClient::logout`) and the server requirement: `logout` needs `settings.server`; VT_SERVER supplies it. If the flow skips the backend call in some branch, correct the test to hit the real path.

- [ ] **Step 2: Run to verify it fails**

Run: `cd cli && cargo test --test cli_binary_mock_test auth_logout_never`
Expected: FAIL — file contains `token: sekret123` (the merged-struct save persists the env value).

- [ ] **Step 3: Implement the helper + refactor**

In `cli/src/config/settings.rs` add:

```rust
/// Load the config file as a YAML mapping, apply `edit`, and write it back.
/// Missing/empty files start from an empty mapping. Env-sourced values can
/// never leak because only the file's own content is read and written.
pub(crate) fn mutate_config_file(edit: impl FnOnce(&mut serde_yaml::Value)) -> Result<()> {
    let path = config_path_pub()?;
    let mut root: serde_yaml::Value = match std::fs::read_to_string(&path) {
        Ok(text) if !text.trim().is_empty() => serde_yaml::from_str(&text)?,
        _ => serde_yaml::Value::Mapping(serde_yaml::Mapping::new()),
    };
    if !root.is_mapping() {
        return Err(VtCliError::Config(format!(
            "config file {} is not a YAML mapping",
            path.display()
        )));
    }
    edit(&mut root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, serde_yaml::to_string(&root)?)?;
    Ok(())
}
```

(`config_path_pub` — or make it accessible: `Settings::config_path()` is already `pub`; call it as `Settings::config_path()?`. Free function needs no `Self`.)

Refactor every mutator to file-scoped form (the struct field assignment stays for in-process reads, but persistence goes through `mutate_config_file`):

```rust
    pub fn clear_token(&mut self) -> Result<()> {
        self.token = None;
        self.api_key = None;
        mutate_config_file(|root| {
            if let Some(m) = root.as_mapping_mut() {
                m.remove(serde_yaml::Value::String("token".into()));
                m.remove(serde_yaml::Value::String("api_key".into()));
            }
        })
    }

    pub fn set_token(&mut self, token: String) -> Result<()> {
        self.token = Some(token.clone());
        mutate_config_file(|root| {
            root["token"] = serde_yaml::Value::String(token.clone());
        })
    }
```

Same pattern for `set_api_key`, `set_server`, `set_inference_server`, `set_inference_api_key`.

In `cli/src/cli/auth.rs` `login`: replace the `settings.set_server(..); settings.set_token(..); settings.default_user_id = Some(user_id); settings.save()` sequence with one `mutate_config_file` closure setting `server`, `token`, `default_user_id` (keep the in-memory `settings` field assignments for the success message path only if needed — otherwise drop them). Also refactor `config.rs`'s `Set` arm to call `mutate_config_file` with its existing edit logic (the Batch 3 file-scoped block becomes the closure body) — behavior must stay byte-identical; its two tests are the gate.

- [ ] **Step 4: Run tests + gates**

Run: `cd cli && cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: all pass — including `config_set_never_persists_env_credentials` and the Batch 3 roundtrip (behavior frozen); gates clean.

- [ ] **Step 5: Commit**

```bash
git add cli/src/config/settings.rs cli/src/cli/auth.rs cli/src/cli/config.rs cli/tests/cli_binary_mock_test.rs
git commit -m "fix: file-scoped config writes so env credentials never persist"
```

---

### Task 3 (A): completion hardening

**Files:**
- Modify: `cli/src/cli/completions.rs` (`COMPLETE_ENV_VAR` → `"VT_CLI_COMPLETE"`; trim leading blank line in registration output)
- Modify: `cli/tests/completions_test.rs`, `cli/tests/cli_binary_mock_test.rs` (6 new candidate tests; smoke updates; strip-list gaps)
- Modify: `cli/README.md` (protocol mention), `cli/CHANGELOG.md`

**Interfaces:**
- Produces: registration scripts + hook keyed on `VT_CLI_COMPLETE` (breaking for anyone who scripted the old var); no other behavior change.

- [ ] **Step 1: Write the failing tests**

Append to `cli/tests/completions_test.rs` (clone the dataset-candidates test pattern; use each source's REAL wire facts from the completer implementation in `cli/src/cli/completions.rs` — the mock paths below mirror them):

```rust
#[tokio::test]
async fn version_candidates_scoped_by_dataset() {
    // completer source: DatasetApi::list_versions(ds, 1, N)
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.DatasetService/ListVersions")
        .match_body(mockito::Matcher::JsonString(r#"{"datasetId":"ds_1","page":1,"pageSize":50}"#.into()))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"data":[{"id":"ver_1","name":"v1"}]}"#)
        .create_async()
        .await;
    let client = client_for(&server);
    let cands = completions::version_candidates(&client, "ds_1").await.unwrap();
    assert!(cands.iter().any(|c| c.value.as_str() == "ver_1"), "{cands:?}");
}

#[tokio::test]
async fn train_job_candidates_return_ids() {
    // completer source: the ListTrainingJobs unary_call used by cli/train.rs
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/connect/vt.service.v1.ModelService/ListTrainingJobs")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"success":true,"data":[{"id":"job_1","status":"running"}]}"#)
        .create_async()
        .await;
    let client = client_for(&server);
    let cands = completions::train_job_candidates(&client).await.unwrap();
    assert!(cands.iter().any(|c| c.value.as_str() == "job_1"), "{cands:?}");
}

#[tokio::test]
async fn device_candidates_return_ids() { /* same pattern, DeviceService/ListDevices */ }

#[tokio::test]
async fn stream_candidates_return_ids() { /* same pattern, InferenceClient list_streams, real wire from api/inference.rs */ }

#[tokio::test]
async fn eval_candidates_return_ids() { /* same pattern, list_eval_jobs */ }

#[tokio::test]
async fn tune_candidates_return_ids() { /* same pattern, list_tuning_jobs */ }
```

NOTE: the exact function names above (`version_candidates`, `train_job_candidates`, …) must match what Task 4 of Batch 3 actually named the source fns — read `cli/src/cli/completions.rs` first and use its real names/visibility; if a source fn is private, make it `pub(crate)`… the integration tests need `pub`. Body assertions: write each mock from the completer's actual JSON access (`r["data"][].id` etc.), not from this sketch.

Also in `cli_binary_mock_test.rs`: update `completions_bash_smoke_registers_dynamic_hook`'s env-var assertion to `VT_CLI_COMPLETE`; remove the duplicate assertion noted in the Batch 3 review (two adjacent smokes asserting `vt-cli`); add the missing `env_remove`s (`VT_DEFAULT_USER_ID`, `VT_CACHE_DIR`, `VT_ROBOFLOW_API_KEY`, `VT_ROBOFLOW_WORKSPACE`) to the two hermetic roundtrip tests.

- [ ] **Step 2: Run to verify they fail**

Run: `cd cli && cargo test --test completions_test`
Expected: FAIL — fn names missing/private; the env-var smokes pass until the rename lands (order: rename first, then the new source tests compile against real names).

- [ ] **Step 3: Implement**

1. `COMPLETE_ENV_VAR` → `"VT_CLI_COMPLETE"` (one const; `.var(...)` and `write_registration(...)` both take it — the emitted scripts embed it automatically). Registration output's leading blank line: trim the generated script before writing to stdout in the `completions --shell` arm (e.g. build into a String buffer and `println!("{}", script.trim_start())` — or `trim_start_matches('\n')`; pick per how the blank line manifests for each shell).
2. Expose the six source fns `pub` with their real names; write the six tests against their real wire access.
3. README: update the completion-protocol mention (`COMPLETE` → `VT_CLI_COMPLETE`). CHANGELOG "Changed (Batch 4)" gains: "Completion env var renamed `COMPLETE` → `VT_CLI_COMPLETE` (scripts that exported the old var must update)."

- [ ] **Step 4: Run tests + gates**

Run: `cd cli && cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: all pass; gates clean. Wire-protocol probe for the report: `VT_CLI_COMPLETE=bash _CLAP_COMPLETE_INDEX=3 <bin> -- vt-cli dataset get ''` still returns candidates.

- [ ] **Step 5: Commit**

```bash
git add cli/src/cli/completions.rs cli/tests/completions_test.rs cli/tests/cli_binary_mock_test.rs cli/README.md cli/CHANGELOG.md
git commit -m "feat: tool-specific completion env var and candidate source tests"
```

---

### Task 4 (W): `--wait` resilience + honest prints

**Files:**
- Modify: `cli/src/cli/jobs.rs` (retry loop), `cli/src/cli/train.rs` (drop `(0/0 epochs)` from the two poll prints)
- Modify: `cli/tests/jobs_test.rs`, `cli/tests/cli_binary_mock_test.rs`

**Interfaces:**
- Produces: `wait_for_terminal` treats a fetch error as non-terminal — prints `fetch failed, retrying: {e}` to stderr, sleeps `interval`, continues until the deadline; deadline expiry returns the LAST fetch error (more informative than a generic timeout when the network is down). Terminal failure still aborts immediately. Success path unchanged.

- [ ] **Step 1: Write the failing tests**

Append to `cli/tests/jobs_test.rs`:

```rust
#[tokio::test]
async fn wait_retries_transient_fetch_errors_until_success() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    let calls = Arc::new(AtomicUsize::new(0));
    let calls2 = calls.clone();
    let fetch = move || {
        let c = calls2.clone();
        Box::pin(async move {
            let n = c.fetch_add(1, Ordering::SeqCst);
            if n < 2 {
                Err(VtCliError::Network("transient".into()))
            } else {
                Ok("completed".to_string())
            }
        }) as futures::future::BoxFuture<'static, vt_cli::error::Result<String>>
    };
    let job = wait_for_terminal(fetch, |s| terminal_status(s), Duration::from_millis(5), 0, |_| {}).await.unwrap();
    assert_eq!(job, "completed");
}

#[tokio::test]
async fn wait_returns_last_fetch_error_on_deadline() {
    let fetch = || {
        Box::pin(async { Err(VtCliError::Network("down".into())) })
            as futures::future::BoxFuture<'static, vt_cli::error::Result<String>>
    };
    let err = wait_for_terminal(fetch, |s| terminal_status(s), Duration::from_millis(5), 1, |_| {}).await.unwrap_err();
    assert!(err.to_string().contains("down"), "{err}");
}
```

Append to `cli/tests/cli_binary_mock_test.rs`: extend `train_start_wait_exits_zero_when_job_completes` with `assert!(stderr.contains("status=completed"), "{stderr}");` (drop the epochs suffix assertion — the suffix is being removed).

- [ ] **Step 2: Run to verify they fail**

Run: `cd cli && cargo test --test jobs_test wait_retries wait_returns_last`
Expected: FAIL — current code aborts on first fetch error.

- [ ] **Step 3: Implement**

`jobs.rs` `wait_for_terminal` loop head becomes:

```rust
        loop {
            let state = match fetch().await {
                Ok(state) => state,
                Err(e) => {
                    if let Some(d) = deadline {
                        if std::time::Instant::now() >= d {
                            return Err(e);
                        }
                    }
                    eprintln!("fetch failed, retrying: {e}");
                    tokio::time::sleep(interval).await;
                    continue;
                }
            };
            on_poll(&state);
            // …terminal check + timeout + sleep unchanged…
```

`train.rs`: in the `--wait` poll print and the `--watch` render, drop the `({}/{} epochs)` suffix → `"  status={}"` / the watch line's status field only.

- [ ] **Step 4: Run tests + gates**

Run: `cd cli && cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: all pass; gates clean.

- [ ] **Step 5: Commit**

```bash
git add cli/src/cli/jobs.rs cli/src/cli/train.rs cli/tests/jobs_test.rs cli/tests/cli_binary_mock_test.rs
git commit -m "feat: retry transient fetch errors in wait and drop noisy epoch suffix"
```

---

### Task 5 (X): cosmetic closeout

**Files:**
- Modify: `cli/src/cli/video.rs` (memory Table-empty gate), `cli/src/cli/mod.rs` (manpage BrokenPipe)
- Modify: `cli/tests/cli_binary_mock_test.rs` (append)

- [ ] **Step 1: Write the failing test**

Append to `cli/tests/cli_binary_mock_test.rs`:

```rust
#[tokio::test]
async fn video_memory_empty_table_prints_message() {
    // Verify the real wire from api/inference.rs get_video_memory (or its
    // caller in video.rs) before trusting this mock; correct the mock.
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("POST", "/inference.VideoService/GetVideoMemory")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"entries":[]}"#)
        .create_async()
        .await;
    let (ok, stdout, stderr) = run_cli_env(
        server.url().as_str(),
        &[("VT_INFERENCE_SERVER", server.url().as_str())],
        &["video", "memory", "s_1", "--event-type", "foo"],
    ).await;
    assert!(ok, "stderr:\n{stderr}");
    assert!(stdout.trim().is_empty(), "table-empty must not print a header-only table: {stdout:?}");
}
```

NOTE: mock path/shape is a sketch — verify from `video.rs`'s Memory arm + `api/inference.rs`/proto, and fix the mock (the real Memory call may need `stream_id` in the body).

- [ ] **Step 2: Run to verify it fails**

Run: `cd cli && cargo test --test cli_binary_mock_test video_memory_empty`
Expected: FAIL — stdout contains the header-only table.

- [ ] **Step 3: Implement**

1. `video.rs` Memory arm: gate the `print_list` call on Table-empty → `eprintln!("No memory entries found."); return Ok(());` (same pattern as train gpu after its Batch 3 fix).
2. `cli/src/cli/mod.rs` Manpage arm: ignore `ErrorKind::BrokenPipe` from `render`:

```rust
            Commands::Manpage => {
                use miette::IntoDiagnostic;
                let mut out = std::io::stdout().lock();
                if let Err(e) = clap_mangen::Man::new(Cli::command()).render(&mut out) {
                    if e.kind() != std::io::ErrorKind::BrokenPipe {
                        return Err(e).into_diagnostic();
                    }
                }
                Ok(())
            }
```

- [ ] **Step 4: Run tests + gates**

Run: `cd cli && cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check`
Expected: all pass; gates clean. (`vt-cli manpage | head -1` must now exit 0 silently — include in report.)

- [ ] **Step 5: Commit**

```bash
git add cli/src/cli/video.rs cli/src/cli/mod.rs cli/tests/cli_binary_mock_test.rs
git commit -m "fix: cosmetic closeout for video memory and manpage pipes"
```

---

### Task 6: CHANGELOG sync + final gates

- [ ] **Step 1:** CHANGELOG "Changed (Batch 4)" section complete: not-found → 5; `VT_CLI_COMPLETE` rename; file-scoped config writes (env credentials never persisted — the security note); `--wait` retries transient errors. Verify against the actual diffs; no duplicates with Batch 3 sections.
- [ ] **Step 2:** README consistency pass: exit-code table (5 covers backend not-found now), completions protocol var, no other drift (grep-driven).
- [ ] **Step 3:** `cd cli && cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check` — all green.

```bash
git add cli/CHANGELOG.md cli/README.md
git commit -m "docs: sync changelog and readme for batch 4"
```

---

## Batch 4 self-review (done at plan-writing time)

- **Coverage:** every deferred ledger item is either implemented (not-found→5, validate_api_key, logout/login/api-key-use file-scope, VT_CLI_COMPLETE, 6 candidate tests, --wait retry, 0/0 suffix, stderr assert, video memory, manpage EPIPE, strip-list gaps, duplicate smoke, registration blank line) or explicitly skipped in standing ruling 2 (--watch terminal exit, config get plaintext, completer word-recovery, zsh compinit timing).
- **Risk notes:** Task 2's refactor touches the auth-critical login/logout path — the frozen `config.rs` tests and new regression tests are the gate; Task 3's test names must match Batch 3's real completer fn names (verify-first note embedded); Task 5's video-memory mock is a sketch (note embedded).
- **Order:** Task 1 → 2 → 3 → 4 → 5 → 6 sequential; no inter-task file contention beyond the test file (append-only).
