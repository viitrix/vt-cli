use crate::cli::vt_client;
use crate::config::Settings;
use crate::error::Result;
use clap::Subcommand;

#[derive(Subcommand)]
pub enum LabelingCommands {
    Labels {
        #[arg(long)]
        task_id: Option<String>,
    },
    CreateLabel {
        name: String,
        #[arg(long)]
        task_id: Option<String>,
    },
    DeleteLabel {
        #[arg(long)]
        task_id: String,
        label_id: String,
        /// Skip confirmation (required in non-interactive sessions)
        #[arg(short = 'y', long)]
        yes: bool,
    },
    UpdateLabel {
        #[arg(long)]
        task_id: String,
        label_id: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        color: Option<String>,
    },
    Images {
        #[arg(long)]
        task_id: Option<String>,
        #[arg(long)]
        page: Option<i32>,
        #[arg(long)]
        page_size: Option<i32>,
        #[arg(long)]
        status: Option<String>,
    },
    GetImage {
        #[arg(long)]
        task_id: String,
        image_id: String,
    },

    UpdateImage {
        #[arg(long)]
        task_id: String,
        image_id: String,
        #[arg(long)]
        status: Option<String>,
    },

    CleanImages {
        #[arg(long)]
        task_id: String,
        image_ids: Vec<String>,
        /// Skip confirmation (required in non-interactive sessions)
        #[arg(short = 'y', long)]
        yes: bool,
    },

    MoveImages {
        #[arg(long)]
        task_id: String,
        image_ids: Vec<String>,
        #[arg(long)]
        target_task_id: String,
    },
    Annotate {
        #[arg(long)]
        task_id: String,
        image_id: String,
        #[arg(long)]
        model_id: String,
        /// Model class -> dataset label mapping, repeatable (model=dataset).
        /// The platform resolves --model-id as a model VERSION id: pick one
        /// from `vt-cli version list --model <model id>`.
        #[arg(long = "label-mapping")]
        label_mapping: Vec<String>,
        /// Auto-create dataset labels for model classes absent from the mapping.
        #[arg(long)]
        add_missing: bool,
    },

    /// Batch pre-annotate a task's images with a model. Writes review-needed
    /// `source:'ai'` suggestions by default; `--auto-accept` stores them as
    /// formal boxes instead, so the dataset flows into training export with no
    /// per-image accept step. This is the batch counterpart of `annotate`,
    /// which is single-image and never persists (ADR-0005).
    Preannotate {
        #[arg(long)]
        task_id: String,
        #[arg(long)]
        model_id: String,
        /// Model class -> dataset label mapping, repeatable (model=dataset).
        /// The platform resolves --model-id as a model VERSION id: pick one
        /// from `vt-cli version list --model <model id>`.
        #[arg(long = "label-mapping")]
        label_mapping: Vec<String>,
        /// Auto-create dataset labels for model classes absent from the mapping.
        #[arg(long)]
        add_missing: bool,
        #[arg(long)]
        conf_threshold: Option<f32>,
        /// Process at most N images; 0/omitted = every image in the task.
        #[arg(long)]
        limit: Option<i32>,
        /// Skip images that already carry a formal annotation.
        #[arg(long)]
        skip_annotated: bool,
        /// Store the run's boxes as formal annotations (no per-image accept).
        #[arg(long)]
        auto_accept: bool,
        /// Restrict the run to these image ids (repeatable).
        #[arg(long = "image-id")]
        image_ids: Vec<String>,
        /// Wait for the run to finish; optional max seconds (bare `--wait` = no timeout)
        #[arg(long, num_args = 0..=1, default_missing_value = "0")]
        wait: Option<u64>,
    },
    /// Show one pre-annotation run, or the most recent runs of a task.
    PreannotateStatus {
        /// Opaque run id from `labeling preannotate`
        run_id: Option<String>,
        /// List the task's most recent runs instead of one run id
        #[arg(long)]
        task_id: Option<String>,
        /// Max summaries to list with --task-id (server clamps)
        #[arg(long)]
        limit: Option<i32>,
    },
    /// Cancel a queued or running pre-annotation run.
    PreannotateCancel {
        run_id: String,
    },
}

impl LabelingCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let client = vt_client(&settings)?;
        let svc = "vt.service.v1.LabelingService";
        match self {
            LabelingCommands::Labels { task_id } => {
                let r: serde_json::Value = client
                    .unary_call(svc, "ListLabels", &serde_json::json!({ "taskId": task_id }))
                    .await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["data"]);
                    return Ok(());
                }
                for x in r["data"].as_array().unwrap_or(&vec![]) {
                    println!("{} {}", x["id"], x["name"]);
                }
            }
            LabelingCommands::CreateLabel { name, task_id } => {
                let r: serde_json::Value = client
                    .unary_call(
                        svc,
                        "CreateLabel",
                        &serde_json::json!({ "name": name, "taskId": task_id }),
                    )
                    .await?;
                println!("created: {}", r["id"]);
            }
            LabelingCommands::DeleteLabel {
                task_id,
                label_id,
                yes,
            } => {
                crate::output::confirm_destructive(
                    &format!("label '{label_id}' of task '{task_id}'"),
                    *yes,
                )?;
                let _: serde_json::Value = client
                    .unary_call(
                        svc,
                        "DeleteLabel",
                        &serde_json::json!({ "taskId": task_id, "labelId": label_id }),
                    )
                    .await?;
                println!("deleted");
            }
            LabelingCommands::UpdateLabel {
                task_id,
                label_id,
                name,
                color,
            } => {
                let r: serde_json::Value = client.unary_call(svc, "UpdateLabel", &serde_json::json!({ "taskId": task_id, "labelId": label_id, "name": name, "color": color })).await?;
                println!("{}", r["message"]);
            }
            LabelingCommands::Images {
                task_id,
                page,
                page_size,
                status,
            } => {
                let r: serde_json::Value = client.unary_call(svc, "ListImages", &serde_json::json!({ "taskId": task_id, "page": page.unwrap_or(1), "pageSize": page_size.unwrap_or(20), "status": status })).await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["data"]);
                    return Ok(());
                }
                for x in r["data"].as_array().unwrap_or(&vec![]) {
                    println!("{} {} status={}", x["id"], x["filename"], x["status"]);
                }
            }
            LabelingCommands::GetImage { task_id, image_id } => {
                let r: serde_json::Value = client
                    .unary_call(
                        svc,
                        "GetImage",
                        &serde_json::json!({ "taskId": task_id, "imageId": image_id }),
                    )
                    .await?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r["data"]).unwrap_or_default()
                );
            }
            LabelingCommands::UpdateImage {
                task_id,
                image_id,
                status,
            } => {
                let r: serde_json::Value = client.unary_call(svc, "UpdateImage", &serde_json::json!({ "taskId": task_id, "imageId": image_id, "status": status })).await?;
                println!("{}", r["message"]);
            }
            LabelingCommands::CleanImages {
                task_id,
                image_ids,
                yes,
            } => {
                crate::output::confirm_destructive(
                    &format!("{} image(s) of task '{}'", image_ids.len(), task_id),
                    *yes,
                )?;
                let r: serde_json::Value = client
                    .unary_call(
                        svc,
                        "CleanImages",
                        &serde_json::json!({ "taskId": task_id, "imageIds": image_ids }),
                    )
                    .await?;
                println!("{}", r["count"]);
            }
            LabelingCommands::MoveImages {
                task_id,
                image_ids,
                target_task_id,
            } => {
                let r: serde_json::Value = client.unary_call(svc, "MoveImages", &serde_json::json!({ "taskId": task_id, "imageIds": image_ids, "targetTaskId": target_task_id })).await?;
                println!("{}", r["count"]);
            }
            LabelingCommands::Annotate {
                task_id,
                image_id,
                model_id,
                label_mapping,
                add_missing,
            } => {
                let payload =
                    build_annotate_payload(task_id, image_id, model_id, &label_mapping, *add_missing)?;
                let r: serde_json::Value = client.unary_call(svc, "AutoAnnotateImage", &payload).await?;
                println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
            }
            LabelingCommands::Preannotate {
                task_id,
                model_id,
                label_mapping,
                add_missing,
                conf_threshold,
                limit,
                skip_annotated,
                auto_accept,
                image_ids,
                wait,
            } => {
                let payload = build_preannotate_payload(
                    task_id,
                    model_id,
                    label_mapping,
                    *add_missing,
                    *conf_threshold,
                    *limit,
                    *skip_annotated,
                    *auto_accept,
                    image_ids,
                )?;
                let r: serde_json::Value =
                    client.unary_call(svc, "CreatePreannotationRun", &payload).await?;
                if r["success"] == serde_json::Value::Bool(false) {
                    return Err(crate::error::VtCliError::Api(
                        r["message"].as_str().unwrap_or("pre-annotation run rejected").to_string(),
                    ));
                }
                let run_id = r["runId"].as_str().unwrap_or_default().to_string();
                println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
                if let Some(timeout_secs) = *wait {
                    let client = client.clone();
                    let poll_id = run_id.clone();
                    let state = super::jobs::wait_for_terminal(
                        || {
                            let client = client.clone();
                            let run_id = poll_id.clone();
                            Box::pin(async move {
                                client
                                    .unary_call(
                                        svc,
                                        "GetPreannotationRun",
                                        &serde_json::json!({ "runId": run_id }),
                                    )
                                    .await
                            })
                        },
                        |s: &serde_json::Value| {
                            preannotation_terminal(s["status"].as_str().unwrap_or_default())
                        },
                        std::time::Duration::from_secs(super::jobs::POLL_INTERVAL_SECS),
                        timeout_secs,
                        |s| {
                            eprintln!(
                                "  status={} {}/{} suggested={} failed={}",
                                s["status"].as_str().unwrap_or_default(),
                                count_of(&s, "processed"),
                                count_of(&s, "total"),
                                count_of(&s, "suggested"),
                                count_of(&s, "failedImages"),
                            )
                        },
                    )
                    .await?;
                    if !run_id.is_empty() {
                        eprintln!("run {run_id} finished: {state}");
                    }
                }
            }
            LabelingCommands::PreannotateStatus {
                run_id,
                task_id,
                limit,
            } => {
                if let Some(run_id) = run_id {
                    let r: serde_json::Value = client
                        .unary_call(
                            svc,
                            "GetPreannotationRun",
                            &serde_json::json!({ "runId": run_id }),
                        )
                        .await?;
                    println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
                } else {
                    let task_id = task_id.as_deref().ok_or_else(|| {
                        crate::error::VtCliError::InvalidInput(
                            "preannotate-status needs a run id or --task-id".to_string(),
                        )
                    })?;
                    let r: serde_json::Value = client
                        .unary_call(
                            svc,
                            "ListRecentPreannotationRuns",
                            &serde_json::json!({ "taskId": task_id, "limit": limit }),
                        )
                        .await?;
                    if crate::output::output_format() == crate::output::OutputFormat::Json {
                        crate::output::print_raw_json(&r["runs"]);
                        return Ok(());
                    }
                    for run in r["runs"].as_array().unwrap_or(&vec![]) {
                        println!(
                            "{} {} {}/{} suggested={}",
                            run["runId"].as_str().unwrap_or_default(),
                            run["status"].as_str().unwrap_or_default(),
                            count_of(run, "processed"),
                            count_of(run, "total"),
                            count_of(run, "suggested"),
                        );
                    }
                }
            }
            LabelingCommands::PreannotateCancel { run_id } => {
                let r: serde_json::Value = client
                    .unary_call(
                        svc,
                        "CancelPreannotationRun",
                        &serde_json::json!({ "runId": run_id }),
                    )
                    .await?;
                println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
            }
        }
        Ok(())
    }
}

/// Build the AutoAnnotateImage request payload. `label_mapping` entries are
/// `model=dataset` pairs translated into the proto's
/// `labelMapping { entries, addMissing }`; omitted entirely when neither
/// mapping nor add_missing is given (server-side default: unmapped model
/// classes are dropped by the label-mapping filter).
fn build_annotate_payload(
    task_id: &str,
    image_id: &str,
    model_id: &str,
    label_mapping: &[String],
    add_missing: bool,
) -> Result<serde_json::Value> {
    let mut payload = serde_json::json!({
        "taskId": task_id,
        "imageId": image_id,
        "modelId": model_id,
    });
    if let Some(mapping) = build_label_mapping(label_mapping, add_missing)? {
        payload["labelMapping"] = mapping;
    }
    Ok(payload)
}

/// Translate `model=dataset` pairs into the proto's
/// `labelMapping { entries, addMissing }`. Returns `None` when neither a
/// mapping nor `add_missing` is given (server-side default: unmapped model
/// classes are dropped by the label-mapping filter).
fn build_label_mapping(
    label_mapping: &[String],
    add_missing: bool,
) -> Result<Option<serde_json::Value>> {
    if label_mapping.is_empty() && !add_missing {
        return Ok(None);
    }
    let mut entries = serde_json::Map::new();
    for pair in label_mapping {
        let (model_class, dataset_label) = pair
            .split_once('=')
            .ok_or_else(|| crate::error::VtCliError::InvalidInput(format!(
                "--label-mapping expects model=dataset, got '{pair}'"
            )))?;
        entries.insert(model_class.trim().to_string(), serde_json::Value::String(dataset_label.trim().to_string()));
    }
    Ok(Some(serde_json::json!({
        "entries": entries,
        "addMissing": add_missing,
    })))
}

/// Build the CreatePreannotationRun request payload. Optional proto3 fields
/// are omitted rather than sent as defaults so the server's own semantics
/// apply (`limit` 0 = whole task, `auto_accept` false = review-needed
/// suggestions, empty `image_ids` = the task's images).
#[allow(clippy::too_many_arguments)]
fn build_preannotate_payload(
    task_id: &str,
    model_id: &str,
    label_mapping: &[String],
    add_missing: bool,
    conf_threshold: Option<f32>,
    limit: Option<i32>,
    skip_annotated: bool,
    auto_accept: bool,
    image_ids: &[String],
) -> Result<serde_json::Value> {
    let mut payload = serde_json::json!({
        "taskId": task_id,
        "modelId": model_id,
    });
    if let Some(mapping) = build_label_mapping(label_mapping, add_missing)? {
        payload["labelMapping"] = mapping;
    }
    if let Some(conf) = conf_threshold {
        payload["confThreshold"] = serde_json::json!(conf);
    }
    if let Some(limit) = limit {
        payload["limit"] = serde_json::json!(limit);
    }
    if skip_annotated {
        payload["skipAnnotated"] = serde_json::json!(true);
    }
    if auto_accept {
        payload["autoAccept"] = serde_json::json!(true);
    }
    if !image_ids.is_empty() {
        payload["imageIds"] = serde_json::json!(image_ids);
    }
    Ok(payload)
}

/// Terminal mapping for pre-annotation run states. `jobs::terminal_status`
/// covers the train/eval/tune vocabulary, where success is `completed`; a
/// finished pre-annotation batch reports `done`. Unknown states keep polling.
fn preannotation_terminal(status: &str) -> Option<std::result::Result<(), ()>> {
    match status.to_lowercase().as_str() {
        "done" => Some(Ok(())),
        "failed" | "cancelled" | "canceled" => Some(Err(())),
        _ => None,
    }
}

/// Read a counter out of a pre-annotation run message. proto3 omits scalars at
/// their zero value on the wire, so a queued run has no `processed`/`total`/
/// `suggested` keys at all — printing the raw `Value` would render `null`.
fn count_of(run: &serde_json::Value, field: &str) -> i64 {
    run[field].as_i64().unwrap_or(0)
}

#[cfg(test)]
mod annotate_payload_tests {
    use super::build_annotate_payload;

    #[test]
    fn omits_label_mapping_when_no_flags() {
        let p = build_annotate_payload("t1", "i1", "m1", &[], false).unwrap();
        assert_eq!(p["taskId"], "t1");
        assert_eq!(p["modelId"], "m1");
        assert!(p.get("labelMapping").is_none());
    }

    #[test]
    fn add_missing_sends_empty_entries() {
        let p = build_annotate_payload("t1", "i1", "m1", &[], true).unwrap();
        assert_eq!(p["labelMapping"]["addMissing"], true);
        assert!(p["labelMapping"]["entries"].as_object().unwrap().is_empty());
    }

    #[test]
    fn label_mapping_parses_model_dataset_pairs() {
        let mapping = vec!["car=vehicle".to_string(), "person=行人".to_string()];
        let p = build_annotate_payload("t1", "i1", "m1", &mapping, false).unwrap();
        let entries = p["labelMapping"]["entries"].as_object().unwrap();
        assert_eq!(entries["car"], "vehicle");
        assert_eq!(entries["person"], "行人");
        assert_eq!(p["labelMapping"]["addMissing"], false);
    }

    #[test]
    fn rejects_mapping_pair_without_equals() {
        let p = build_annotate_payload("t1", "i1", "m1", &["car".to_string()], false);
        assert!(p.is_err());
    }
}

#[cfg(test)]
mod preannotate_payload_tests {
    use super::{build_preannotate_payload, preannotation_terminal};

    /// The shape the user-facing task needs: cap the batch, keep only boxes
    /// that are both classes, and write them straight through as formal boxes.
    #[test]
    fn builds_full_batch_request() {
        let mapping = vec!["person=person".to_string(), "car=car".to_string()];
        let ids = vec!["img-1".to_string(), "img-2".to_string()];
        let p = build_preannotate_payload(
            "t1",
            "v_model_1",
            &mapping,
            true,
            Some(0.25),
            Some(1000),
            true,
            true,
            &ids,
        )
        .unwrap();
        assert_eq!(p["taskId"], "t1");
        assert_eq!(p["modelId"], "v_model_1");
        assert_eq!(p["labelMapping"]["entries"]["car"], "car");
        assert_eq!(p["labelMapping"]["addMissing"], true);
        assert_eq!(p["confThreshold"], 0.25);
        assert_eq!(p["limit"], 1000);
        assert_eq!(p["skipAnnotated"], true);
        assert_eq!(p["autoAccept"], true);
        assert_eq!(p["imageIds"].as_array().unwrap().len(), 2);
    }

    /// Unset optionals must be absent, not false/0: the server reads
    /// `autoAccept` presence to decide between suggestions and formal boxes.
    #[test]
    fn omits_unset_optionals() {
        let p = build_preannotate_payload("t1", "m1", &[], false, None, None, false, false, &[])
            .unwrap();
        assert_eq!(p.as_object().unwrap().len(), 2);
        assert!(p.get("labelMapping").is_none());
        assert!(p.get("autoAccept").is_none());
        assert!(p.get("limit").is_none());
        assert!(p.get("imageIds").is_none());
    }

    /// `limit 0` is a real value ("whole task" per the proto), so an explicit
    /// zero must survive rather than be dropped as falsy.
    #[test]
    fn keeps_explicit_zero_limit() {
        let p = build_preannotate_payload("t1", "m1", &[], false, None, Some(0), false, false, &[])
            .unwrap();
        assert_eq!(p["limit"], 0);
    }

    #[test]
    fn rejects_mapping_pair_without_equals() {
        let p = build_preannotate_payload(
            "t1",
            "m1",
            &["car".to_string()],
            false,
            None,
            None,
            false,
            false,
            &[],
        );
        assert!(p.is_err());
    }

    #[test]
    fn terminal_states_are_done_and_failure() {
        assert_eq!(preannotation_terminal("done"), Some(Ok(())));
        assert_eq!(preannotation_terminal("DONE"), Some(Ok(())));
        assert_eq!(preannotation_terminal("failed"), Some(Err(())));
        assert_eq!(preannotation_terminal("cancelled"), Some(Err(())));
        assert_eq!(preannotation_terminal("running"), None);
        assert_eq!(preannotation_terminal("queued"), None);
    }

    #[test]
    fn counters_render_zero_when_proto_omits_them() {
        use super::count_of;
        let queued = serde_json::json!({ "status": "queued", "total": 100 });
        assert_eq!(count_of(&queued, "processed"), 0);
        assert_eq!(count_of(&queued, "total"), 100);
        assert_eq!(count_of(&queued, "suggested"), 0);
        assert_eq!(count_of(&queued, "failedImages"), 0);
    }
}
