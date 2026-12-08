use crate::cli::vt_client;
use crate::config::Settings;
use crate::error::Result;
use clap::Subcommand;

#[derive(Subcommand)]
pub enum MetricsCommands {
    Get { job_id: String },
    Latest { job_id: String },
}

impl MetricsCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let client = vt_client(&settings)?;
        let svc = "vt.service.v1.MetricsService";
        match self {
            MetricsCommands::Get { job_id } => {
                let r: serde_json::Value = client
                    .unary_call(
                        svc,
                        "GetJobMetrics",
                        &serde_json::json!({ "jobId": job_id }),
                    )
                    .await?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r["data"]).unwrap_or_default()
                );
            }
            MetricsCommands::Latest { job_id } => {
                let r: serde_json::Value = client
                    .unary_call(
                        svc,
                        "GetLatestMetrics",
                        &serde_json::json!({ "jobId": job_id }),
                    )
                    .await?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r["data"]).unwrap_or_default()
                );
            }
        }
        Ok(())
    }
}
