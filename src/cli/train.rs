use crate::api::connect_client::VTClient;
use crate::api::{StartTrainRequest, TargetDevice, TrainApi, TrainJob, TrainState};
use crate::config::Settings;
use crate::error::Result;
use clap::Subcommand;
use colored::Colorize;

#[derive(Subcommand)]
pub enum TrainCommands {
    /// Start a training job
    Start {
        /// Model ID
        #[arg(short, long)]
        model: String,

        /// Version ID (for retraining existing version)
        #[arg(short = 'V', long)]
        version: Option<String>,

        /// Dataset ID (labeltask ID, comma-separated for multiple)
        #[arg(short, long)]
        dataset: String,

        /// Deploy target device; picks the backend deploy codes
        /// (zn04/gpu/cpu → see TargetDevice::resolve). Default: gpu.
        #[arg(short = 'T', long, default_value = "gpu", value_enum)]
        target_device: TargetDevice,

        /// Network type (11=Resnet50 for classification, 25=Yolov5s for detection)
        #[arg(short, long)]
        net_type: i32,

        /// Number of epochs
        #[arg(short, long, default_value = "100")]
        epochs: i32,

        /// Batch size (-1 for auto)
        #[arg(short, long, default_value = "-1")]
        batch_size: i32,

        /// GPU IDs (comma-separated, e.g., "0,1")
        #[arg(short, long, default_value = "0")]
        gpu: String,

        /// Number of data-loading worker processes (default: 0)
        #[arg(long, default_value = "0")]
        workers: i32,

        /// Origin (1=auto, 2=pretrained)
        #[arg(long, default_value = "1")]
        origin: i32,

        /// Wait for the job to finish; optional max seconds (bare `--wait` = no timeout)
        #[arg(long, num_args = 0..=1, default_missing_value = "0")]
        wait: Option<u64>,
    },

    /// Stop a training job
    Stop {
        /// Training job ID
        id: String,
    },

    /// Get training job status
    Status {
        /// Training job ID
        id: String,

        /// Poll continuously until Ctrl-C
        #[arg(long)]
        watch: bool,
    },

    /// List available GPUs
    Gpu,

    /// List training jobs (status filter optional)
    List {
        /// Filter by job status (queued/running/completed/failed)
        #[arg(long)]
        status: Option<String>,
        /// Filter by model version ID
        #[arg(long)]
        model_version_id: Option<String>,
    },

    /// Cancel all training jobs for a model version
    CancelVersion {
        /// Model version ID
        #[arg(long)]
        model_version_id: String,
    },

    /// Retry a training job
    Retry {
        /// Training job ID
        job_id: String,
    },

    /// Show training queue status (pending/running/completed/failed)
    QueueStatus,

    /// Get model export status
    ExportStatus {
        /// Model ID
        #[arg(long)]
        model_id: String,
        /// Version ID
        #[arg(long)]
        version_id: String,
    },
}

impl TrainCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let server = settings.get_server()?;
        let token = settings.get_token().ok();
        let client = VTClient::from_server(&server, token.as_deref())?;

        match self {
            TrainCommands::Start {
                model,
                version,
                dataset,
                target_device,
                net_type,
                epochs,
                batch_size,
                gpu,
                workers,
                origin,
                wait,
            } => {
                self.start(
                    &client,
                    model,
                    version.as_deref(),
                    dataset,
                    *target_device,
                    *net_type,
                    *epochs,
                    *batch_size,
                    gpu,
                    *workers,
                    *origin,
                    *wait,
                )
                .await
            }
            TrainCommands::Stop { id } => self.stop(&client, id).await,
            TrainCommands::Status { id, watch } => self.status(&client, id, *watch).await,
            TrainCommands::Gpu => self.list_gpus(&client).await,
            TrainCommands::List {
                status,
                model_version_id,
            } => {
                let r: serde_json::Value = client.unary_call("vt.service.v1.TrainingService", "ListTrainingJobs", &serde_json::json!({ "page": 1, "pageSize": 20, "status": status, "modelVersionId": model_version_id })).await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["data"]);
                    return Ok(());
                }
                for j in r["data"].as_array().unwrap_or(&vec![]) {
                    println!("{} {} status={}", j["id"], j["modelVersionId"], j["status"]);
                }
                Ok(())
            }
            TrainCommands::CancelVersion { model_version_id } => {
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.TrainingService",
                        "CancelTrainingJobByVersion",
                        &serde_json::json!({ "modelVersionId": model_version_id }),
                    )
                    .await?;
                println!("{}", r["message"]);
                Ok(())
            }
            TrainCommands::Retry { job_id } => {
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.TrainingService",
                        "RetryTrainingJob",
                        &serde_json::json!({ "jobId": job_id }),
                    )
                    .await?;
                println!("{}", r["message"]);
                Ok(())
            }
            TrainCommands::QueueStatus => {
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.TrainingService",
                        "GetQueueStatus",
                        &serde_json::json!({}),
                    )
                    .await?;
                println!(
                    "pending={} running={} completed={} failed={}",
                    r["data"]["pending"],
                    r["data"]["running"],
                    r["data"]["completed"],
                    r["data"]["failed"]
                );
                Ok(())
            }
            TrainCommands::ExportStatus {
                model_id,
                version_id,
            } => {
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.TrainingService",
                        "GetExportStatus",
                        &serde_json::json!({ "modelId": model_id, "versionId": version_id }),
                    )
                    .await?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r["data"]).unwrap_or_default()
                );
                Ok(())
            }
        }
    }

    // Flags map 1:1 to CLI options; grouping into a params struct is out of scope.
    #[allow(clippy::too_many_arguments)]
    async fn start(
        &self,
        client: &VTClient,
        model_id: &str,
        version_id: Option<&str>,
        dataset_id: &str,
        target_device: TargetDevice,
        net_type: i32,
        epochs: i32,
        batch_size: i32,
        gpu: &str,
        workers: i32,
        origin: i32,
        wait: Option<u64>,
    ) -> Result<()> {
        let req = StartTrainRequest {
            model_id: model_id.to_string(),
            version_id: version_id.unwrap_or("").to_string(),
            dataset_id: Some(dataset_id.to_string()),
            target_device,
            net_type,
            gpu: gpu.to_string(),
            epochs: Some(epochs),
            batch_size: Some(batch_size),
            workers,
            origin,
            ..Default::default()
        };

        eprintln!("Starting training job...");
        eprintln!("  Model: {}", model_id);
        if let Some(v) = version_id {
            eprintln!("  Version: {}", v);
        }
        eprintln!("  Dataset: {}", dataset_id);
        eprintln!("  Target Device: {}", target_device.display_name());
        eprintln!("  Network Type: {}", net_type);
        eprintln!("  Epochs: {}", epochs);
        eprintln!("  Batch Size: {}", batch_size);
        eprintln!("  Workers: {}", workers);
        eprintln!("  GPU: {}", gpu);

        let job_id = TrainApi::start(client, req).await?;

        eprintln!("{} Training job started!", "✓".green());
        println!("  Job ID: {}", job_id);

        if let Some(timeout_secs) = wait {
            let client = client.clone();
            let job_id = job_id.clone();
            super::jobs::wait_for_terminal(
                move || {
                    let client = client.clone();
                    let job_id = job_id.clone();
                    Box::pin(async move { TrainApi::status(&client, &job_id).await })
                },
                |j: &TrainJob| match j.status {
                    TrainState::Completed => Some(Ok(())),
                    TrainState::Failed | TrainState::Stopped => Some(Err(())),
                    TrainState::Pending | TrainState::Running => None,
                },
                std::time::Duration::from_secs(super::jobs::POLL_INTERVAL_SECS),
                timeout_secs,
                |j| eprintln!("  status={}", j.status),
            )
            .await?;
        }

        Ok(())
    }

    async fn stop(&self, client: &VTClient, id: &str) -> Result<()> {
        TrainApi::stop(client, id).await?;
        eprintln!("{} Training job stopped!", "✓".green());

        Ok(())
    }

    async fn status(&self, client: &VTClient, id: &str, watch: bool) -> Result<()> {
        if watch {
            use std::io::Write;
            loop {
                let job = TrainApi::status(client, id).await?;
                print!("\x1b[2K\rstatus={}", job.status);
                std::io::stdout().flush()?;
                tokio::time::sleep(std::time::Duration::from_secs(
                    super::jobs::POLL_INTERVAL_SECS,
                ))
                .await;
            }
        }

        let job = TrainApi::status(client, id).await?;

        println!("Training Job Status:");
        println!("  ID: {}", job.id);
        println!("  Status: {}", job.status);
        println!(
            "  Progress: {:.1}% ({}/{})",
            job.progress * 100.0,
            job.current_epoch,
            job.total_epochs
        );

        if let Some(metrics) = job.metrics {
            println!("\n  Metrics:");
            if let Some(loss) = metrics.loss {
                println!("    Loss: {:.4}", loss);
            }
            if let Some(acc) = metrics.accuracy {
                println!("    Accuracy: {:.4}", acc);
            }
            if let Some(p) = metrics.precision {
                println!("    Precision: {:.4}", p);
            }
            if let Some(r) = metrics.recall {
                println!("    Recall: {:.4}", r);
            }
        }

        Ok(())
    }

    async fn list_gpus(&self, client: &VTClient) -> Result<()> {
        let result = TrainApi::get_idle_gpu(client).await?;

        #[derive(serde::Serialize, tabled::Tabled)]
        struct GpuRow {
            id: i32,
            name: String,
            status: String,
        }
        let rows: Vec<GpuRow> = result
            .gpus
            .iter()
            .map(|g| GpuRow {
                id: g.id,
                name: g.name.clone(),
                status: if g.is_free != 0 { "Free" } else { "Busy" }.to_string(),
            })
            .collect();

        if rows.is_empty() && crate::output::output_format() == crate::output::OutputFormat::Table {
            eprintln!("No GPUs available.");
            return Ok(());
        }

        // JSON rows stay plain; colored status is kept table-only (tabled has
        // no ANSI support, so colored cells must not go through print_table).
        if crate::output::output_format() == crate::output::OutputFormat::Json {
            crate::output::print_list(&rows, crate::output::OutputFormat::Json);
            return Ok(());
        }

        eprintln!("Available GPUs ({} available):", result.available);
        for gpu in &rows {
            let status = if gpu.status == "Free" {
                "Free".green()
            } else {
                "Busy".yellow()
            };
            println!("  ID: {}  Name: {}  Status: {}", gpu.id, gpu.name, status);
        }

        Ok(())
    }
}
