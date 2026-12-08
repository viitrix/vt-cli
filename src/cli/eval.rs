use std::path::Path;

use clap::Subcommand;
use colored::Colorize;

use crate::api::InferenceClient;
use crate::config::Settings;
use crate::error::Result;
use crate::generated::{
    CreateEvalRequest, DownloadEvalAllRequest, DownloadEvalFileRequest, EvalParams,
};

#[derive(Subcommand)]
pub enum EvalCommands {
    /// Start an evaluation job
    Start {
        model_id: String,
        #[arg(short, long)]
        dataset: String,
        #[arg(short = 't', long)]
        dtype: String,
        #[arg(long)]
        batch_size: Option<u32>,
        #[arg(long)]
        conf_threshold: Option<f32>,
        /// Wait for the job to finish; optional max seconds (bare `--wait` = no timeout)
        #[arg(long, num_args = 0..=1, default_missing_value = "0")]
        wait: Option<u64>,
    },

    /// List evaluation jobs
    List,

    /// Get evaluation job status
    Status { job_id: String },

    /// Get evaluation result
    Result { job_id: String },

    /// Delete an evaluation job
    Delete {
        job_id: String,
        /// Skip confirmation (required in non-interactive sessions)
        #[arg(short = 'y', long)]
        yes: bool,
    },

    /// Download a single eval output file
    Download {
        job_id: String,
        file_name: String,
        #[arg(short, long)]
        out: String,
    },

    /// Download all eval output files into a directory
    DownloadAll {
        job_id: String,
        #[arg(short, long)]
        out: String,
    },
}

impl EvalCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let server = settings.get_inference_server()?;
        let client = InferenceClient::new(&server, settings.get_inference_api_key().as_deref());

        match self {
            EvalCommands::Start {
                model_id,
                dataset,
                dtype,
                batch_size,
                conf_threshold,
                wait,
            } => {
                let params = EvalParams {
                    batch_size: *batch_size,
                    conf_threshold: *conf_threshold,
                    ..Default::default()
                };

                let request = CreateEvalRequest {
                    model_id: model_id.clone(),
                    dataset_path: dataset.clone(),
                    dataset_type: dtype.clone(),
                    params: Some(params).into(),
                    ..Default::default()
                };

                eprintln!("Starting evaluation job...");
                let response = client.create_eval_job(&request).await?;
                eprintln!("{} Job created: {}", "✓".green(), response.job_id);

                if let Some(timeout_secs) = *wait {
                    let job_id = response.job_id.clone();
                    super::jobs::wait_for_terminal(
                        || {
                            let client = client.clone();
                            let job_id = job_id.clone();
                            Box::pin(async move { client.get_eval_job(&job_id).await })
                        },
                        |j| super::jobs::terminal_status(&j.status),
                        std::time::Duration::from_secs(super::jobs::POLL_INTERVAL_SECS),
                        timeout_secs,
                        |j| eprintln!("  status={}", j.status),
                    )
                    .await?;
                }
            }

            EvalCommands::List => {
                eprintln!("Fetching evaluation jobs...");
                let response = client.list_eval_jobs().await?;
                #[derive(serde::Serialize, tabled::Tabled)]
                struct JobRow {
                    id: String,
                    model: String,
                    status: String,
                }
                let rows: Vec<JobRow> = response
                    .jobs
                    .iter()
                    .map(|j| JobRow {
                        id: j.job_id.clone(),
                        model: j.model_id.clone(),
                        status: j.status.clone(),
                    })
                    .collect();
                if rows.is_empty()
                    && crate::output::output_format() == crate::output::OutputFormat::Table
                {
                    eprintln!("No evaluation jobs.");
                    return Ok(());
                }
                if !rows.is_empty() {
                    eprintln!("Found {} jobs:", rows.len());
                }
                crate::output::print_list(&rows, crate::output::output_format());
            }

            EvalCommands::Status { job_id } => {
                let job = client.get_eval_job(job_id).await?;
                println!("Job: {}", job.job_id);
                println!("  Model: {}", job.model_id);
                println!("  Status: {}", job.status);
                if let Some(p) = job.progress {
                    println!("  Progress: {:.0}%", p * 100.0);
                }
            }

            EvalCommands::Result { job_id } => {
                let result = client.get_eval_result(job_id).await?;
                println!("Result for job {}", job_id);
                println!("  Precision: {:.2}", result.precision);
                println!("  Recall: {:.2}", result.recall);
                println!("  F1: {:.2}", result.f1_score);
                println!("  mAP@50: {:.2}", result.map50);
                println!("  mAP@50-95: {:.2}", result.map50_95);
            }

            EvalCommands::Delete { job_id, yes } => {
                crate::output::confirm_destructive(&format!("eval job '{job_id}'"), *yes)?;
                client.delete_eval_job(job_id).await?;
                eprintln!("{} Job {} deleted", "✓".green(), job_id);
            }

            EvalCommands::Download {
                job_id,
                file_name,
                out,
            } => {
                let req = DownloadEvalFileRequest {
                    job_id: job_id.clone(),
                    file_name: file_name.clone(),
                    ..Default::default()
                };
                client.download_eval_file(&req, Path::new(out)).await?;
                eprintln!("{} Downloaded {}", "✓".green(), out);
            }

            EvalCommands::DownloadAll { job_id, out } => {
                let dir = Path::new(out);
                tokio::fs::create_dir_all(dir).await?;
                let req = DownloadEvalAllRequest {
                    job_id: job_id.clone(),
                    ..Default::default()
                };
                client.download_eval_all(&req, dir).await?;
                eprintln!("{} Downloaded eval files to {}", "✓".green(), out);
            }
        }

        Ok(())
    }
}
