//! `vt-cli pipeline` -- the plan object: create, inspect, and drive stages.
//!
//! This command group is the *only* write path for plans (ADR-0003): the
//! agent runs stages through it and records what it actually executed, so a
//! plan stays replayable after the CLI's flag shapes move on.

use std::path::PathBuf;

use clap::Subcommand;
use colored::Colorize;
use serde::Serialize;

use crate::api::connect_client::VTClient;
use crate::api::pipeline::{Plan, PipelineApi};
use crate::config::Settings;
use crate::error::Result;
use crate::output::{output_format, OutputFormat};

#[derive(Subcommand)]
pub enum PipelineCommands {
    /// Create a plan (starts in awaiting_approval)
    Create {
        /// The user's natural-language requirement
        #[arg(long)]
        requirement: String,
        /// JSON: {kind: file|rtsp, ref, sha256?}
        #[arg(long, default_value = "{}")]
        source_json: String,
        /// JSON: {task, classes}
        #[arg(long, default_value = "{}")]
        intent_json: String,
        /// JSON: probe results
        #[arg(long, default_value = "{}")]
        probe_json: String,
        /// JSON: {hit, model_id, version_id, reason}
        #[arg(long, default_value = "{}")]
        reuse_json: String,
        /// JSON: deployment targets
        #[arg(long, default_value = "[]")]
        targets_json: String,
        /// JSON array of {stage_id, kind, params, gate}
        #[arg(long)]
        stages_json: String,
    },
    /// Show one plan
    Get {
        /// Plan id (p_...)
        plan_id: String,
    },
    /// List plans
    List {
        /// Filter by plan status
        #[arg(long)]
        status: Option<String>,
        /// Page number (1-based)
        #[arg(long, default_value_t = 1)]
        page: i32,
        /// Page size
        #[arg(long, default_value_t = 20)]
        page_size: i32,
    },
    /// Approve a plan so its stages may run
    Approve {
        /// Plan id (p_...)
        plan_id: String,
    },
    /// Claim a stage for execution
    StageStart {
        /// Plan id (p_...)
        plan_id: String,
        /// Stage id (s1_probe, ...)
        stage_id: String,
        /// Owner label recorded on the stage lock
        #[arg(long)]
        owner: Option<String>,
        /// Take the stage even if it is running, done, blocked, failed or skipped
        #[arg(long)]
        force: bool,
        /// Write stage-scoped secrets to this path with mode 0600.
        ///
        /// The file is shell-sourceable (`export EDGEBOX_PASSWORD='…'`) so the
        /// password never appears in the command line that gets recorded as the
        /// stage's audit trail. Source it in the SAME shell command that calls
        /// the device CLI: the harness shell sandbox scrubs credential-shaped
        /// names from a spawned shell's environment, so an export in an earlier
        /// command does not survive.
        #[arg(long, value_name = "PATH")]
        secrets_out: Option<PathBuf>,
    },
    /// Finish a stage and record what was actually executed
    StageFinish {
        /// Plan id (p_...)
        plan_id: String,
        /// Stage id (s1_probe, ...)
        stage_id: String,
        /// done|waiting|blocked|failed|skipped
        #[arg(long)]
        status: String,
        /// JSON: produced ids (dataSetId, jobId, ...)
        #[arg(long)]
        artifacts_json: Option<String>,
        /// The command actually executed (audit trail)
        #[arg(long)]
        command: Option<String>,
        /// JSON: output excerpt, --help deltas
        #[arg(long)]
        audit_json: Option<String>,
        /// JSON: gate outcome
        #[arg(long)]
        gate_result_json: Option<String>,
        /// Raw backend error, verbatim (required for --status failed)
        #[arg(long)]
        error: Option<String>,
    },
    /// Refresh a plan's liveness marker
    Heartbeat {
        /// Plan id (p_...)
        plan_id: String,
    },
}

impl PipelineCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let server = settings.get_server()?;
        let token = settings.get_token().ok();
        let client = VTClient::from_server(&server, token.as_deref())?;

        match self {
            PipelineCommands::Create {
                requirement,
                source_json,
                intent_json,
                probe_json,
                reuse_json,
                targets_json,
                stages_json,
            } => {
                let plan_id = PipelineApi::create(
                    &client,
                    requirement,
                    source_json,
                    intent_json,
                    probe_json,
                    reuse_json,
                    targets_json,
                    stages_json,
                )
                .await?;
                eprintln!("{} plan created {}", "✓".green(), plan_id);
                println!("{}", render_created_plan_id(&plan_id, output_format()));
                Ok(())
            }
            PipelineCommands::Get { plan_id } => {
                let plan = PipelineApi::get(&client, plan_id).await?;
                println!("{}", render_plan(&plan, output_format()));
                Ok(())
            }
            PipelineCommands::List {
                status,
                page,
                page_size,
            } => {
                let (plans, _total) =
                    PipelineApi::list(&client, status.as_deref(), *page, *page_size).await?;
                // Match the repo-wide convention (eval/tune/dataset/model/video):
                // only a TABLE run short-circuits on an empty result. Under
                // --output json a consumer must receive `[]`, not zero bytes.
                if plans.is_empty() && output_format() == OutputFormat::Table {
                    eprintln!("No plans found.");
                    return Ok(());
                }
                crate::output::print_list(&plans, output_format());
                Ok(())
            }
            PipelineCommands::Approve { plan_id } => {
                PipelineApi::approve(&client, plan_id).await?;
                eprintln!("{} plan approved {}", "✓".green(), plan_id);
                Ok(())
            }
            PipelineCommands::StageStart {
                plan_id,
                stage_id,
                owner,
                force,
                secrets_out,
            } => {
                let outcome = match PipelineApi::start_stage(
                    &client,
                    plan_id,
                    stage_id,
                    owner.as_deref(),
                    *force,
                )
                .await
                {
                    Ok(outcome) => outcome,
                    Err(err) => {
                        // A start that failed released nothing, so the path
                        // must not keep the previous stage's file: "the file
                        // exists" has to mean "this stage released a
                        // credential" on the failure path too, or a consumer
                        // that ignores the exit code sources the previous
                        // device's password.
                        discard_stage_secrets(secrets_out.as_deref());
                        return Err(err);
                    }
                };
                if let Some(path) = secrets_out {
                    if !apply_stage_secrets(path, &outcome.secrets_json)? {
                        // Not an error: a stage that needs no secret is
                        // legitimate. But the operator cannot tell that apart
                        // from "the platform holds no credential for this
                        // device", which is the one that ends in an auth
                        // failure, so say which one happened.
                        eprintln!(
                            "{} stage {} released no device credential; removed {}. If this is a \
                             device.push stage, DEVICE_CREDENTIALS has no entry for its device_id.",
                            "!".yellow(),
                            stage_id,
                            path.display()
                        );
                    }
                }
                eprintln!("{} stage {} -> {}", "✓".green(), stage_id, outcome.status);
                println!("{}", outcome.status);
                Ok(())
            }
            PipelineCommands::StageFinish {
                plan_id,
                stage_id,
                status,
                artifacts_json,
                command,
                audit_json,
                gate_result_json,
                error,
            } => {
                if status == "failed" && error.is_none() {
                    return Err(crate::error::VtCliError::InvalidInput(
                        "stage-finish --status failed requires --error with the raw backend error"
                            .to_string(),
                    ));
                }
                let new_status = PipelineApi::finish_stage(
                    &client,
                    plan_id,
                    stage_id,
                    status,
                    artifacts_json.as_deref(),
                    command.as_deref(),
                    audit_json.as_deref(),
                    gate_result_json.as_deref(),
                    error.as_deref(),
                )
                .await?;
                eprintln!("{} stage {} -> {}", "✓".green(), stage_id, new_status);
                println!("{new_status}");
                Ok(())
            }
            PipelineCommands::Heartbeat { plan_id } => {
                PipelineApi::heartbeat(&client, plan_id).await?;
                eprintln!("{} heartbeat {}", "✓".green(), plan_id);
                Ok(())
            }
        }
    }
}

/// Pull `device_password` out of a stage-secrets JSON object.
///
/// Returns `None` for an empty or unparsable payload: a stage that needs no
/// secret also yields none, and that is not an error worth failing a stage
/// start over.
fn device_password_from(secrets_json: &str) -> Option<String> {
    if secrets_json.trim().is_empty() {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(secrets_json).ok()?;
    value
        .get("device_password")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

/// Write the password as a shell-sourceable file readable only by its owner.
#[cfg(unix)]
fn write_secrets_file(path: &std::path::Path, password: &str) -> Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        // Creation mode only, so the file is never briefly world-readable. It
        // is ignored for a file that already exists -- the fchmod below is
        // what actually guarantees the mode.
        .mode(0o600)
        .open(path)?;
    // `OpenOptions::mode` is an open(2) *creation* argument: on a pre-existing
    // 0644 file it does nothing, and truncate+rewrite would leave the device
    // admin password readable by every process in the container. Set it on the
    // open handle (fchmod) rather than by path, so the mode is a property of
    // every write and cannot be raced by a symlink swap between open and chmod.
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    // Single-quoted with embedded quotes escaped: the value is a device admin
    // password and may contain shell metacharacters.
    writeln!(
        file,
        "export EDGEBOX_PASSWORD='{}'",
        password.replace('\'', r"'\''")
    )?;
    Ok(())
}

/// Windows build: no POSIX mode bits. The file is created under the user's
/// profile and inherits that directory's ACL; the stage-secrets flow is still
/// driven from a POSIX shell, so keep the payload identical.
#[cfg(not(unix))]
fn write_secrets_file(path: &std::path::Path, password: &str) -> Result<()> {
    use std::io::Write as _;

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    writeln!(
        file,
        "export EDGEBOX_PASSWORD='{}'",
        password.replace('\'', r"'\''")
    )?;
    Ok(())
}

/// Remove a secrets file for a stage that released no credential.
///
/// A missing file is the success case, not an error: the caller's `. <path>`
/// then fails loudly instead of sourcing a credential belonging to some other
/// device.
fn remove_secrets_file(path: &std::path::Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

/// Clear the `--secrets-out` path after a stage start that released nothing.
///
/// The failure path needs the same invariant as the no-credential branch of
/// `apply_stage_secrets`: the file's existence must mean "this stage released a
/// credential". A start that errored released none, so a file left at the path
/// by an earlier stage would authenticate the next push against whichever
/// device that stage addressed.
///
/// A cleanup failure is reported but never returned: the caller is about to
/// fail with the start error, and that is the error they have to act on.
fn discard_stage_secrets(path: Option<&std::path::Path>) {
    let Some(path) = path else { return };
    if let Err(err) = remove_secrets_file(path) {
        eprintln!(
            "{} could not remove the stale secrets file at {}: {err}",
            "!".yellow(),
            path.display()
        );
    }
}

/// Reconcile the `--secrets-out` path with what this stage actually released.
///
/// Returns whether a credential was written. The file's *existence* has to
/// mean "this stage released a credential": the consumer sources a fixed path
/// (`. ./.stage.secrets` before `ve-cli file upgrade …`), so a file left over
/// from an earlier stage would authenticate the next push against whichever
/// device the previous stage addressed -- and if the fleet shares an admin
/// password, that push would succeed against the wrong box.
///
/// A no-credential stage therefore removes the file rather than writing an
/// empty one: an empty `export EDGEBOX_PASSWORD=''` sourced into the shell is
/// a subtler wrong state than a missing file.
fn apply_stage_secrets(path: &std::path::Path, secrets_json: &str) -> Result<bool> {
    match device_password_from(secrets_json) {
        Some(password) => {
            write_secrets_file(path, &password)?;
            Ok(true)
        }
        None => {
            remove_secrets_file(path)?;
            Ok(false)
        }
    }
}

/// One stage of the `pipeline get` stage table.
#[derive(Serialize, tabled::Tabled)]
struct PlanStageRow<'a> {
    #[tabled(rename = "STAGE ID")]
    stage_id: &'a str,
    #[tabled(rename = "KIND")]
    kind: &'a str,
    #[tabled(rename = "STATUS")]
    status: &'a str,
    #[tabled(rename = "OWNER")]
    owner: &'a str,
    #[tabled(rename = "ERROR")]
    error: &'a str,
}

/// Render `pipeline get`: the plan header plus one row per stage in table mode,
/// the whole plan in JSON mode.
///
/// `get` deliberately returns the full plan rather than the `PlanSummary` the
/// backend's own error messages point at ("inspect the lock with
/// `vt-cli pipeline get <id>`") -- a summary cannot show who holds a stage or
/// what actually ran.
///
/// String-returning rather than printing so both shapes are unit-testable
/// without a live backend.
fn render_plan(plan: &Plan, format: OutputFormat) -> String {
    match format {
        OutputFormat::Json => serde_json::to_string_pretty(plan).unwrap_or_default(),
        OutputFormat::Table => {
            let rows: Vec<PlanStageRow> = plan
                .stages
                .iter()
                .map(|stage| PlanStageRow {
                    stage_id: &stage.stage_id,
                    kind: &stage.kind,
                    status: &stage.status,
                    owner: &stage.owner,
                    error: &stage.error,
                })
                .collect();
            format!(
                "{}\n\n{}",
                crate::output::render_single_row(&plan.summary()),
                crate::output::render_table(&rows)
            )
        }
    }
}

/// `pipeline create` prints the new plan id. Under `--output json` stdout must
/// be valid JSON (the contract every other command holds), so the bare scalar
/// becomes an object; table mode keeps the bare id.
fn render_created_plan_id(plan_id: &str, format: OutputFormat) -> String {
    match format {
        OutputFormat::Json => serde_json::json!({ "planId": plan_id }).to_string(),
        OutputFormat::Table => plan_id.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wire shape the backend actually serves (camelCase keys, typed
    /// scalars, JSON-in-string sub-structures).
    fn wire_plan() -> Plan {
        serde_json::from_str(
            r#"{"planId":"p_1","status":"running","requirement":"检测画面中的男人",
                "sourceJson":"{\"kind\":\"rtsp\"}","intentJson":"{\"task\":\"detection\"}",
                "probeJson":"{\"sampled\":30}","reuseJson":"{\"hit\":true}",
                "targetsJson":"[]","stages":[
                  {"stageId":"s1_probe","kind":"video.probe","status":"running",
                   "owner":"agent-7","paramsJson":"{\"range\":\"0-30\"}",
                   "artifactsJson":"","gateJson":"{}","gateResultJson":"",
                   "actualCommand":"vt-cli video extract-frames --range 0-30",
                   "auditJson":"{\"excerpt\":\"ok\"}","error":"",
                   "startedAt":1757000000,"finishedAt":0},
                  {"stageId":"s2_ingest","kind":"dataset.ingest","status":"failed",
                   "owner":"agent-7","error":"ffmpeg exited with exit status: 1"}
                ],"approvedBy":"1","approvedAt":1757000001,"lastHeartbeat":1757000002,
                "stale":false,"createdAt":1757000000,"updatedAt":1757000002}"#,
        )
        .expect("sample wire plan parses")
    }

    #[test]
    fn get_json_mode_prints_the_whole_plan_not_the_summary() {
        let out = render_plan(&wire_plan(), OutputFormat::Json);
        let v: serde_json::Value = serde_json::from_str(&out).expect("stdout must be valid JSON");

        assert_eq!(v["plan_id"], "p_1");
        // Every PlanData field the summary drops must survive.
        assert_eq!(v["intent_json"], "{\"task\":\"detection\"}");
        assert_eq!(v["probe_json"], "{\"sampled\":30}");
        assert_eq!(v["approved_by"], "1");
        assert_eq!(v["last_heartbeat"], 1757000002);

        let s1 = &v["stages"][0];
        assert_eq!(s1["stage_id"], "s1_probe");
        assert_eq!(s1["status"], "running");
        assert_eq!(s1["owner"], "agent-7");
        assert_eq!(s1["params_json"], "{\"range\":\"0-30\"}");
        assert_eq!(
            s1["actual_command"],
            "vt-cli video extract-frames --range 0-30"
        );
        assert_eq!(s1["started_at"], 1757000000);
        // The failed stage's raw backend error is the audit trail operators
        // are sent to `get` to read.
        assert_eq!(v["stages"][1]["error"], "ffmpeg exited with exit status: 1");
    }

    #[test]
    fn get_table_mode_prints_the_header_then_the_stage_table() {
        let out = render_plan(&wire_plan(), OutputFormat::Table);

        // Header: the summary columns.
        for header in ["PLAN ID", "STATUS", "REQUIREMENT", "STAGES", "STALE"] {
            assert!(out.contains(header), "header missing {header}:\n{out}");
        }
        assert!(out.contains("p_1"));
        // `running` and `failed` are neither done nor skipped, so 0/2.
        assert!(out.contains("0/2"));
        // Stage table: one row per stage, with the lock and error visible.
        for column in ["STAGE ID", "KIND", "STATUS", "OWNER", "ERROR"] {
            assert!(out.contains(column), "column missing {column}:\n{out}");
        }
        assert!(out.contains("s1_probe"));
        assert!(out.contains("video.probe"));
        assert!(out.contains("agent-7"));
        assert!(out.contains("failed"));
        assert!(out.contains("ffmpeg exited with exit status: 1"));
    }

    #[test]
    fn create_json_mode_prints_a_json_object_not_a_bare_scalar() {
        let out = render_created_plan_id("p_new", OutputFormat::Json);
        let v: serde_json::Value = serde_json::from_str(&out).expect("stdout must be valid JSON");
        assert_eq!(v["planId"], "p_new");
    }

    #[test]
    fn create_table_mode_keeps_the_bare_id() {
        assert_eq!(render_created_plan_id("p_new", OutputFormat::Table), "p_new");
    }

    #[test]
    fn device_password_from_reads_the_password_and_tolerates_absent_payloads() {
        assert_eq!(
            device_password_from(r#"{"device_password":"pw12"}"#),
            Some("pw12".to_string())
        );
        // A stage that needs no secret yields none, and that is not an error
        // worth failing a stage start over.
        for payload in ["", "   ", "not json", r#"{"other":"x"}"#, "{}"] {
            assert_eq!(device_password_from(payload), None, "payload: {payload:?}");
        }
        assert_eq!(device_password_from(r#"{"device_password":""}"#), None);
    }

    /// The two `--secrets-out` branches: a stage that released a credential
    /// owns the file, a stage that released none must leave nothing behind.
    #[test]
    fn no_credential_removes_a_stale_secrets_file_instead_of_leaving_it() {
        let dir = std::env::temp_dir().join(format!("vt-cli-stale-{}", std::process::id()));
        let path = dir.join("stage.secrets");
        // The previous stage of the SAME plan run left its device's password
        // at the fixed path the consumer sources.
        write_secrets_file(&path, "previous-box-password").expect("stale file is planted");
        assert!(path.exists());

        let wrote = apply_stage_secrets(&path, "").expect("no-credential branch succeeds");

        assert!(!wrote, "nothing was released, so nothing may be written");
        assert!(
            !path.exists(),
            "a stale credential must not survive a stage that released none"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn no_credential_with_no_file_creates_nothing() {
        let dir = std::env::temp_dir().join(format!("vt-cli-nocred-{}", std::process::id()));
        let path = dir.join("stage.secrets");

        // Both shapes of "released nothing": a stage kind outside the
        // allowlist, and a device the platform holds no credential for.
        for payload in ["", "{}", r#"{"other":"x"}"#] {
            let wrote = apply_stage_secrets(&path, payload).expect("no-credential branch succeeds");
            assert!(!wrote, "payload {payload:?} must not write");
            assert!(
                !path.exists(),
                "payload {payload:?} must not create an empty export line"
            );
        }

        // And a released credential still overwrites the path as before.
        assert!(apply_stage_secrets(&path, r#"{"device_password":"pw12"}"#).expect("write branch"));
        assert_eq!(
            std::fs::read_to_string(&path).expect("secrets file is readable"),
            "export EDGEBOX_PASSWORD='pw12'\n"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn write_secrets_file_is_sourced_back_verbatim_by_a_shell() {
        let dir = std::env::temp_dir().join(format!("vt-cli-secrets-{}", std::process::id()));
        let path = dir.join("nested").join("s3.secrets");
        // A device admin password is not under our control, so it may contain
        // single quotes and other shell metacharacters. If the escaping were
        // wrong the sourcing shell would either mangle the value or execute
        // part of it -- and the mangled value is what would be sent to the box.
        let password = r"p'w$1`2; echo pwned";
        write_secrets_file(&path, password).expect("secrets file is written");

        let content = std::fs::read_to_string(&path).expect("secrets file is readable");
        assert_eq!(
            content,
            format!(
                "export EDGEBOX_PASSWORD='{}'\n",
                password.replace('\'', r"'\''")
            )
        );

        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&path)
            .expect("secrets file metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "the password file must be owner-only");

        // The contract T6 depends on: `. <file>` in the SAME shell command as
        // the device CLI puts the password in the environment unchanged.
        let sourced = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!(
                ". {} && printf %s \"$EDGEBOX_PASSWORD\"",
                path.display()
            ))
            .output()
            .expect("sh runs");
        assert_eq!(
            String::from_utf8_lossy(&sourced.stdout),
            password,
            "sourcing the file must reproduce the password byte for byte"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// The file's mode is the *only* thing protecting the device admin
    /// password, and `OpenOptions::mode` is an `open(2)` **creation** argument:
    /// it is ignored when the file already exists. A path anything had
    /// previously created under a normal umask (0644) therefore stayed 0644
    /// after being truncated and rewritten -- readable by every process in the
    /// container. A suite that only ever writes to a fresh path passes either
    /// way, which is how that survived the first pass.
    #[test]
    fn write_secrets_file_tightens_a_preexisting_world_readable_file() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = std::env::temp_dir().join(format!("vt-cli-mode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let path = dir.join("stage.secrets");

        // What a `touch` (or an earlier, unrelated writer) leaves behind.
        std::fs::write(&path, "stale contents\n").expect("pre-existing file");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))
            .expect("pre-existing mode is set");
        assert_eq!(
            std::fs::metadata(&path)
                .expect("pre-existing metadata")
                .permissions()
                .mode()
                & 0o777,
            0o644,
            "the fixture must start out readable by others"
        );

        write_secrets_file(&path, "pw12").expect("secrets file is written");

        assert_eq!(
            std::fs::metadata(&path)
                .expect("secrets file metadata")
                .permissions()
                .mode()
                & 0o777,
            0o600,
            "rewriting an existing path must not leave the password readable by others"
        );
        assert_eq!(
            std::fs::read_to_string(&path).expect("secrets file is readable"),
            "export EDGEBOX_PASSWORD='pw12'\n"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// A stage start that *failed* released nothing, so it must not leave the
    /// previous stage's file behind either. Same invariant as the no-credential
    /// branch: "the file exists" has to mean "this stage released a credential",
    /// or a consumer that ignores the exit code sources the wrong device.
    #[test]
    fn failed_stage_start_leaves_no_stale_secrets_file() {
        let dir = std::env::temp_dir().join(format!("vt-cli-failedstart-{}", std::process::id()));
        let path = dir.join("stage.secrets");

        write_secrets_file(&path, "previous-box-password").expect("stale file is planted");
        assert!(path.exists());

        discard_stage_secrets(Some(&path));

        assert!(
            !path.exists(),
            "a failed stage start must not leave the previous credential at the path"
        );

        // A start with no --secrets-out has nothing to reconcile: it must not
        // panic, and it must not touch some other path.
        discard_stage_secrets(None);

        std::fs::remove_dir_all(&dir).ok();
    }
}
