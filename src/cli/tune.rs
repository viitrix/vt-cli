use clap::Subcommand;
use colored::Colorize;

use crate::api::InferenceClient;
use crate::config::Settings;
use crate::error::Result;
use crate::generated::{
    tuning_data_source, tuning_objective, CountObjective, CreateTuningRequest, ThresholdObjective,
    TuningDataSource, TuningObjective, TuningStreamConfig,
};

#[derive(Subcommand)]
pub enum TuneCommands {
    /// Start a tuning job
    Start {
        #[arg(short, long)]
        model: String,
        #[arg(short, long)]
        dataset: String,
        /// threshold:<metric>:<target> | count:<target>:<condition_type>
        #[arg(long)]
        objective: String,
        #[arg(long)]
        max_iterations: Option<u32>,
        /// Use a stream datasource instead of a dataset path
        #[arg(long)]
        stream: Option<String>,
        #[arg(long)]
        sample_count: Option<u32>,
        /// Wait for the job to finish; optional max seconds (bare `--wait` = no timeout)
        #[arg(long, num_args = 0..=1, default_missing_value = "0")]
        wait: Option<u64>,
    },

    /// List tuning jobs
    List,

    /// Get tuning job status
    Status { job_id: String },

    /// Get tuning strategy result
    Strategy { job_id: String },

    /// Delete a tuning job
    Delete {
        job_id: String,
        /// Skip confirmation (required in non-interactive sessions)
        #[arg(short = 'y', long)]
        yes: bool,
    },
}

impl TuneCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let server = settings.get_inference_server()?;
        let client = InferenceClient::new(&server, settings.get_inference_api_key().as_deref());

        match self {
            TuneCommands::Start {
                model,
                dataset,
                objective,
                max_iterations,
                stream,
                sample_count,
                wait,
            } => {
                // Build objective from --objective string, e.g. "threshold:f1:0.8" or "count:5:all"
                let (kind, rest): (&str, &str) =
                    objective.split_once(':').unwrap_or((objective, ""));
                let objective = if kind == "count" {
                    let (target, cond) = rest.split_once(':').unwrap_or((rest, ""));
                    TuningObjective {
                        objective: Some(tuning_objective::Objective::Count(Box::new(
                            CountObjective {
                                target_count: target.parse().unwrap_or(0),
                                condition_type: cond.into(),
                                conditions: Vec::new(),
                                ..Default::default()
                            },
                        ))),
                        ..Default::default()
                    }
                } else {
                    // threshold:<metric>:<target>
                    let (metric, target) = rest.split_once(':').unwrap_or((rest, ""));
                    TuningObjective {
                        objective: Some(tuning_objective::Objective::Threshold(Box::new(
                            ThresholdObjective {
                                metric: metric.into(),
                                target_value: target.parse().unwrap_or(0.5),
                                ..Default::default()
                            },
                        ))),
                        ..Default::default()
                    }
                };
                let data_source = if let Some(sid) = stream {
                    TuningDataSource {
                        source: Some(tuning_data_source::Source::StreamConfig(Box::new(
                            TuningStreamConfig {
                                stream_id: sid.clone(),
                                sample_count: sample_count.unwrap_or(100),
                                ..Default::default()
                            },
                        ))),
                        ..Default::default()
                    }
                } else {
                    TuningDataSource {
                        source: Some(tuning_data_source::Source::DatasetPath(dataset.clone())),
                        ..Default::default()
                    }
                };
                let request = CreateTuningRequest {
                    model_id: model.clone(),
                    data_source: data_source.into(),
                    objective: Some(objective).into(),
                    max_iterations: *max_iterations,
                    ..Default::default()
                };
                let response = client.create_tuning_job(&request).await?;
                eprintln!("{} Job created: {}", "✓".green(), response.job_id);

                if let Some(timeout_secs) = *wait {
                    let job_id = response.job_id.clone();
                    super::jobs::wait_for_terminal(
                        || {
                            let client = client.clone();
                            let job_id = job_id.clone();
                            Box::pin(async move { client.get_tuning_job(&job_id).await })
                        },
                        |j| super::jobs::terminal_status(&j.status),
                        std::time::Duration::from_secs(super::jobs::POLL_INTERVAL_SECS),
                        timeout_secs,
                        |j| eprintln!("  status={}", j.status),
                    )
                    .await?;
                }
            }

            TuneCommands::List => {
                eprintln!("Fetching tuning jobs...");
                let response = client.list_tuning_jobs().await?;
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
                    eprintln!("No tuning jobs.");
                    return Ok(());
                }
                if !rows.is_empty() {
                    eprintln!("Found {} jobs:", rows.len());
                }
                crate::output::print_list(&rows, crate::output::output_format());
            }

            TuneCommands::Status { job_id } => {
                let job = client.get_tuning_job(job_id).await?;
                println!("Job: {}", job.job_id);
                println!("  Model: {}", job.model_id);
                println!("  Status: {}", job.status);
            }

            TuneCommands::Strategy { job_id } => {
                let strategy = client.get_tuning_strategy(job_id).await?;
                println!("Strategy for job {}", job_id);
                if let Some(t) = strategy.threshold_strategy.into_option() {
                    println!("  conf_threshold: {:.3}", t.conf_threshold);
                    println!("  iou_threshold:  {:.3}", t.iou_threshold);
                } else {
                    eprintln!("No threshold strategy returned.");
                }
            }

            TuneCommands::Delete { job_id, yes } => {
                crate::output::confirm_destructive(&format!("tune job '{job_id}'"), *yes)?;
                client.delete_tuning_job(job_id).await?;
                eprintln!("{} Job {} deleted", "✓".green(), job_id);
            }
        }

        Ok(())
    }
}
