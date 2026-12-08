//! Dynamic shell completion: API-backed ID candidates plus per-shell
//! registration scripts.
//!
//! Driven by `clap_complete`'s `VT_CLI_COMPLETE=<shell>` protocol (see
//! [`complete_env`]): the shell script re-invokes this binary, and the engine
//! dispatches each value position to the [`ArgValueCompleter`] attached in
//! [`command`]. Every candidate fetch degrades to empty candidates on any
//! error and never prints diagnostics.

use std::ffi::{OsStr, OsString};
use std::future::Future;
use std::time::Duration;

use clap::CommandFactory as _;
use clap_complete::engine::{ArgValueCompleter, CompletionCandidate};
use clap_complete::env::EnvCompleter;

use crate::api::connect_client::VTClient;
use crate::api::InferenceClient;
use crate::api::{DatasetApi, DatasetFilter, ModelApi, ModelFilter};
use crate::config::Settings;

/// Name of the env var the shell scripts set to select the completer shell.
/// Tool-specific (`VT_CLI_COMPLETE`, not the generic `COMPLETE`) so it cannot
/// collide with other clap_complete-based programs on the user's PATH.
pub const COMPLETE_ENV_VAR: &str = "VT_CLI_COMPLETE";
/// Binary name used in registration scripts (`bin` and `completer`).
const BIN_NAME: &str = "vt-cli";
/// Hard cap for a single candidate fetch; completion must never hang a shell.
const FETCH_TIMEOUT: Duration = Duration::from_secs(2);
/// Page size for list fetches backing candidates.
const FETCH_PAGE_SIZE: u32 = 100;

/// `dataset version {get,delete,release}` subcommands whose second positional
/// (version ID) is scoped by the first (dataset ID).
const VERSION_VALUE_SUBCOMMANDS: [&str; 3] = ["get", "delete", "release"];

// ============== Entry points ==============

/// Hook for `main`: handle a `VT_CLI_COMPLETE=<shell>` completion request and
/// exit, or return so the CLI runs normally. Must run before the async runtime
/// starts (completers block on their own single-threaded runtime, which tokio
/// forbids from inside an execution context).
pub fn complete_env() {
    clap_complete::env::CompleteEnv::with_factory(command)
        .var(COMPLETE_ENV_VAR)
        .bin(BIN_NAME)
        .completer(BIN_NAME)
        .complete();
}

/// The CLI command with value completers attached, as fed to `CompleteEnv`.
///
/// Attachment is by (subcommand path, arg id) and degrades silently: if the
/// CLI drifts (renamed subcommand/arg), that position simply loses its
/// candidates instead of panicking at completion time.
pub fn command() -> clap::Command {
    let mut cmd = crate::cli::Cli::command();

    attach(&mut cmd, &["dataset", "get"], "id", dataset_completer);
    attach(&mut cmd, &["dataset", "delete"], "id", dataset_completer);
    attach(
        &mut cmd,
        &["dataset", "update"],
        "dataset_id",
        dataset_completer,
    );
    attach(
        &mut cmd,
        &["dataset", "export"],
        "dataset_id",
        dataset_completer,
    );
    attach(
        &mut cmd,
        &["dataset", "auto-label"],
        "dataset_id",
        dataset_completer,
    );
    attach(
        &mut cmd,
        &["dataset", "stop-auto-label"],
        "dataset_id",
        dataset_completer,
    );
    for sub in VERSION_VALUE_SUBCOMMANDS {
        attach(
            &mut cmd,
            &["dataset", "version", sub],
            "version",
            dataset_version_completer,
        );
    }

    attach(&mut cmd, &["model", "get"], "model_id", model_completer);
    attach(&mut cmd, &["model", "update"], "model_id", model_completer);
    attach(&mut cmd, &["model", "delete"], "model_id", model_completer);

    attach(&mut cmd, &["train", "stop"], "id", training_job_completer);
    attach(&mut cmd, &["train", "status"], "id", training_job_completer);
    attach(
        &mut cmd,
        &["train", "retry"],
        "job_id",
        training_job_completer,
    );

    attach(&mut cmd, &["device", "get"], "device_id", device_completer);
    attach(
        &mut cmd,
        &["device", "delete"],
        "device_id",
        device_completer,
    );
    attach(
        &mut cmd,
        &["device", "status"],
        "device_id",
        device_completer,
    );

    attach(
        &mut cmd,
        &["stream", "delete"],
        "stream_id",
        stream_completer,
    );
    attach(
        &mut cmd,
        &["stream", "results"],
        "stream_id",
        stream_completer,
    );

    for sub in ["status", "result", "download", "download-all"] {
        attach(&mut cmd, &["eval", sub], "job_id", eval_job_completer);
    }
    for sub in ["status", "strategy", "delete"] {
        attach(&mut cmd, &["tune", sub], "job_id", tuning_job_completer);
    }

    cmd
}

/// Emit the dynamic-aware registration script for `shell` (the
/// `completions --shell` subcommand). Shells without a dynamic completer
/// produce no output.
pub fn emit_registration(
    shell: clap_complete::Shell,
    buf: &mut dyn std::io::Write,
) -> std::io::Result<()> {
    use clap_complete::env::{Bash, Elvish, Fish, Powershell, Zsh};

    let completer: &dyn EnvCompleter = match shell {
        clap_complete::Shell::Bash => &Bash,
        clap_complete::Shell::Elvish => &Elvish,
        clap_complete::Shell::Fish => &Fish,
        clap_complete::Shell::PowerShell => &Powershell,
        clap_complete::Shell::Zsh => &Zsh,
        // `Shell` is non_exhaustive; unknown shells get no registration.
        _ => return Ok(()),
    };
    completer.write_registration(COMPLETE_ENV_VAR, BIN_NAME, BIN_NAME, BIN_NAME, buf)
}

// ============== Completer wiring ==============

/// Attach `completer` to the positional `arg_id` of the subcommand at `path`.
fn attach(
    cmd: &mut clap::Command,
    path: &[&str],
    arg_id: &str,
    completer: fn(&OsStr) -> Vec<CompletionCandidate>,
) {
    let Some((first, rest)) = path.split_first() else {
        return;
    };
    let Some(child) = cmd.find_subcommand_mut(first) else {
        return;
    };
    if rest.is_empty() {
        attach_arg(child, arg_id, completer);
    } else {
        attach(child, rest, arg_id, completer);
    }
}

fn attach_arg(
    cmd: &mut clap::Command,
    arg_id: &str,
    completer: fn(&OsStr) -> Vec<CompletionCandidate>,
) {
    if !cmd.get_arguments().any(|a| a.get_id() == arg_id) {
        return;
    }
    // `mut_arg` consumes the command; round-trip it through `mem::take`.
    let taken = std::mem::take(cmd);
    *cmd = taken.mut_arg(arg_id, |arg| arg.add(ArgValueCompleter::new(completer)));
}

/// Filter fetched candidates by the prefix typed so far (lazy completers are
/// not prefix-filtered by the engine).
fn prefix_filter(cands: Vec<CompletionCandidate>, current: &OsStr) -> Vec<CompletionCandidate> {
    let current = current.to_string_lossy();
    cands
        .into_iter()
        .filter(|c| {
            c.get_value()
                .to_string_lossy()
                .starts_with(current.as_ref())
        })
        .collect()
}

/// Block on `fut` with the fetch timeout. Timeout or runtime failure yields
/// the empty default; the caller is a synchronous completion process, never
/// inside a tokio execution context.
fn block_candidates<T: Default>(fut: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()
        .and_then(|rt| {
            // `timeout` must be created inside the runtime context: its
            // underlying `Sleep` needs the timer driver at creation time.
            rt.block_on(async { tokio::time::timeout(FETCH_TIMEOUT, fut).await })
                .ok()
        })
        .unwrap_or_default()
}

/// One candidate; `help` (e.g. the display name) is omitted when empty.
fn with_help(value: &str, help: &str) -> CompletionCandidate {
    CompletionCandidate::new(value.to_string())
        .help((!help.is_empty()).then(|| help.to_string().into()))
}

// ============== Lazy completers (called by the engine) ==============

fn dataset_completer(current: &OsStr) -> Vec<CompletionCandidate> {
    let cands = block_candidates(async {
        match vt_server_client() {
            Some(client) => dataset_candidates(&client).await,
            None => Vec::new(),
        }
    });
    prefix_filter(cands, current)
}

fn dataset_version_completer(current: &OsStr) -> Vec<CompletionCandidate> {
    let cands = match preceding_positional_value(VERSION_VALUE_SUBCOMMANDS.as_slice()) {
        Some(dataset_id) => block_candidates(async move {
            match vt_server_client() {
                Some(client) => dataset_version_candidates(&client, &dataset_id).await,
                None => Vec::new(),
            }
        }),
        None => Vec::new(),
    };
    prefix_filter(cands, current)
}

fn model_completer(current: &OsStr) -> Vec<CompletionCandidate> {
    let cands = block_candidates(async {
        match vt_server_client() {
            Some(client) => model_candidates(&client).await,
            None => Vec::new(),
        }
    });
    prefix_filter(cands, current)
}

fn training_job_completer(current: &OsStr) -> Vec<CompletionCandidate> {
    let cands = block_candidates(async {
        match vt_server_client() {
            Some(client) => training_job_candidates(&client).await,
            None => Vec::new(),
        }
    });
    prefix_filter(cands, current)
}

fn device_completer(current: &OsStr) -> Vec<CompletionCandidate> {
    let cands = block_candidates(async {
        match vt_server_client() {
            Some(client) => device_candidates(&client).await,
            None => Vec::new(),
        }
    });
    prefix_filter(cands, current)
}

fn stream_completer(current: &OsStr) -> Vec<CompletionCandidate> {
    let cands = block_candidates(async {
        match inference_client() {
            Some(client) => stream_candidates(&client).await,
            None => Vec::new(),
        }
    });
    prefix_filter(cands, current)
}

fn eval_job_completer(current: &OsStr) -> Vec<CompletionCandidate> {
    let cands = block_candidates(async {
        match inference_client() {
            Some(client) => eval_job_candidates(&client).await,
            None => Vec::new(),
        }
    });
    prefix_filter(cands, current)
}

fn tuning_job_completer(current: &OsStr) -> Vec<CompletionCandidate> {
    let cands = block_candidates(async {
        match inference_client() {
            Some(client) => tuning_job_candidates(&client).await,
            None => Vec::new(),
        }
    });
    prefix_filter(cands, current)
}

// ============== Client construction (all errors -> no candidates) ==============

/// VT server client from the user's real settings; None when unconfigured.
fn vt_server_client() -> Option<VTClient> {
    let settings = Settings::new().ok()?;
    let server = settings.get_server().ok()?;
    let token = settings.get_token().ok();
    VTClient::from_server(&server, token.as_deref()).ok()
}

/// Inference server client from the user's real settings; None on failure.
fn inference_client() -> Option<InferenceClient> {
    let settings = Settings::new().ok()?;
    let server = settings.get_inference_server().ok()?;
    Some(InferenceClient::new(
        &server,
        settings.get_inference_api_key().as_deref(),
    ))
}

// ============== Candidate sources ==============

/// Dataset IDs (help = name) from the VT server.
pub async fn dataset_candidates(client: &VTClient) -> Vec<CompletionCandidate> {
    let filter = DatasetFilter {
        page: Some(1),
        page_size: Some(FETCH_PAGE_SIZE),
        ..Default::default()
    };
    match DatasetApi::list(client, filter).await {
        Ok(resp) => resp
            .data
            .iter()
            .map(|d| with_help(&d.id, &d.name))
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Version IDs (help = name) of one dataset, from the VT server.
pub async fn dataset_version_candidates(
    client: &VTClient,
    dataset_id: &str,
) -> Vec<CompletionCandidate> {
    match DatasetApi::list_versions(client, dataset_id, 1, FETCH_PAGE_SIZE).await {
        Ok(versions) => versions.iter().map(|v| with_help(&v.id, &v.name)).collect(),
        Err(_) => Vec::new(),
    }
}

/// Model IDs (help = name) from the VT server.
pub async fn model_candidates(client: &VTClient) -> Vec<CompletionCandidate> {
    let filter = ModelFilter {
        page: Some(1),
        page_size: Some(FETCH_PAGE_SIZE),
        ..Default::default()
    };
    match ModelApi::list(client, filter).await {
        Ok(resp) => resp
            .models
            .iter()
            .map(|m| with_help(&m.id, &m.name))
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Training job IDs (help = status) via the ListTrainingJobs transport.
pub async fn training_job_candidates(client: &VTClient) -> Vec<CompletionCandidate> {
    let resp: crate::error::Result<serde_json::Value> = client
        .unary_call(
            "vt.service.v1.TrainingService",
            "ListTrainingJobs",
            &serde_json::json!({ "page": 1, "pageSize": FETCH_PAGE_SIZE }),
        )
        .await;
    match resp {
        Ok(value) => id_candidates(value, "data", "status"),
        Err(_) => Vec::new(),
    }
}

/// Device IDs (help = name) via the ListDevices transport.
pub async fn device_candidates(client: &VTClient) -> Vec<CompletionCandidate> {
    let resp: crate::error::Result<serde_json::Value> = client
        .unary_call(
            "vt.service.v1.DeviceService",
            "ListDevices",
            &serde_json::json!({ "page": 1, "pageSize": FETCH_PAGE_SIZE }),
        )
        .await;
    match resp {
        Ok(value) => id_candidates(value, "data", "name"),
        Err(_) => Vec::new(),
    }
}

/// Stream IDs from the inference server.
pub async fn stream_candidates(client: &InferenceClient) -> Vec<CompletionCandidate> {
    match client.list_streams().await {
        Ok(resp) => resp
            .streams
            .iter()
            .map(|s| with_help(&s.stream_id, ""))
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Eval job IDs (help = status) from the inference server.
pub async fn eval_job_candidates(client: &InferenceClient) -> Vec<CompletionCandidate> {
    match client.list_eval_jobs().await {
        Ok(resp) => resp
            .jobs
            .iter()
            .map(|j| with_help(&j.job_id, &j.status))
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Tuning job IDs (help = status) from the inference server.
pub async fn tuning_job_candidates(client: &InferenceClient) -> Vec<CompletionCandidate> {
    match client.list_tuning_jobs().await {
        Ok(resp) => resp
            .jobs
            .iter()
            .map(|j| with_help(&j.job_id, &j.status))
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Candidates from a JSON list response: `list_key` holds rows carrying `id`.
/// Non-string help values are skipped.
fn id_candidates(
    value: serde_json::Value,
    list_key: &str,
    help_key: &str,
) -> Vec<CompletionCandidate> {
    value[list_key]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let id = row["id"].as_str()?;
                    let help = row[help_key].as_str().unwrap_or_default();
                    Some(with_help(id, help))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Recover the positional that precedes the value being completed (the
/// dataset ID scoping `dataset version {get,delete,release}`'s version
/// positional). Lazy completers receive only the current word, so the words
/// are recovered from the completion process's own argv
/// (`vt-cli -- <bin> <words...> <current>`).
fn preceding_positional_value(sub_names: &[&str]) -> Option<String> {
    let args: Vec<OsString> = std::env::args_os().collect();
    let separator = args.iter().position(|a| a == "--")?;
    let words: Vec<String> = args[separator + 1..]
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    preceding_value(&words, sub_names)
}

/// The word following the last `sub_names` occurrence in `words`; None when
/// that word is empty (i.e. the scoped positional itself is being completed).
fn preceding_value(words: &[String], sub_names: &[&str]) -> Option<String> {
    let index = words
        .iter()
        .rposition(|w| sub_names.contains(&w.as_str()))?;
    let value = words.get(index + 1)?;
    if value.is_empty() {
        return None;
    }
    Some(value.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_candidates_returns_the_future_output() {
        assert_eq!(block_candidates(async { 7u32 }), 7);
    }

    #[test]
    fn block_candidates_degrades_to_empty_on_timeout() {
        let started = std::time::Instant::now();
        let out: Vec<String> = block_candidates(async {
            tokio::time::sleep(Duration::from_secs(3)).await;
            vec!["late".to_string()]
        });
        assert!(out.is_empty());
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "must cut off at the fetch timeout"
        );
    }

    #[test]
    fn preceding_value_finds_dataset_id_after_subcommand() {
        let words: Vec<String> = ["dataset", "version", "get", "ds_1", ""]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            preceding_value(&words, &VERSION_VALUE_SUBCOMMANDS),
            Some("ds_1".to_string())
        );
    }

    #[test]
    fn preceding_value_survives_flags_after_the_id() {
        let words: Vec<String> = ["dataset", "version", "get", "ds_1", "--output", "json", ""]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            preceding_value(&words, &VERSION_VALUE_SUBCOMMANDS),
            Some("ds_1".to_string())
        );
    }

    #[test]
    fn preceding_value_empty_when_scoping_positional_is_current() {
        let words: Vec<String> = ["dataset", "version", "get", ""]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(preceding_value(&words, &VERSION_VALUE_SUBCOMMANDS), None);
    }

    #[test]
    fn preceding_value_none_without_subcommand_word() {
        let words: Vec<String> = ["dataset", "list", ""]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(preceding_value(&words, &VERSION_VALUE_SUBCOMMANDS), None);
    }
}
