use crate::cli::vt_client;
use crate::config::Settings;
use crate::error::Result;
use clap::Subcommand;

#[derive(Subcommand)]
pub enum PreprocessCommands {
    Start {
        #[arg(long)]
        task_id: Option<String>,
    },
    Stop {
        #[arg(long)]
        task_id: Option<String>,
    },
    Status {
        #[arg(long)]
        task_id: Option<String>,
    },
}

impl PreprocessCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let client = vt_client(&settings)?;
        let svc = "vt.service.v1.PreprocessingService";
        match self {
            PreprocessCommands::Start { task_id } => {
                let r: serde_json::Value = client
                    .unary_call(
                        svc,
                        "StartPreprocessing",
                        &serde_json::json!({ "taskId": task_id }),
                    )
                    .await?;
                println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
            }
            PreprocessCommands::Stop { task_id } => {
                let _: serde_json::Value = client
                    .unary_call(
                        svc,
                        "StopPreprocessing",
                        &serde_json::json!({ "taskId": task_id }),
                    )
                    .await?;
                println!("stopped");
            }
            PreprocessCommands::Status { task_id } => {
                let r: serde_json::Value = client
                    .unary_call(
                        svc,
                        "GetPreprocessingStatus",
                        &serde_json::json!({ "taskId": task_id }),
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
