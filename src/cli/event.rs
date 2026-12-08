use crate::cli::vt_client;
use crate::config::Settings;
use crate::error::{Result, VtCliError};
use crate::generated::vt::vt::service::v1::{
    Event, TrainingEvent, WatchEventsRequest, WatchTrainingEventsRequest,
};
use clap::Subcommand;

#[derive(Subcommand)]
pub enum EventCommands {
    Watch {
        #[arg(long)]
        training: bool,
        #[arg(long)]
        device_id: Option<String>,
        #[arg(long)]
        model_version_id: Option<String>,
        #[arg(long)]
        job_ids: Vec<String>,
    },
}

impl EventCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let client = vt_client(&settings)?;
        match self {
            EventCommands::Watch {
                training,
                device_id,
                model_version_id,
                job_ids,
            } => {
                if *training {
                    let req = WatchTrainingEventsRequest {
                        model_version_id: model_version_id.clone(),
                        job_ids: job_ids.clone(),
                        ..Default::default()
                    };
                    let mut stream = client
                        .event_client()?
                        .watch_training_events(req)
                        .await
                        .map_err(|e| {
                            VtCliError::Api(format!("watch_training_events failed: {}", e))
                        })?;
                    while let Some(msg) = stream.message::<TrainingEvent>().await.map_err(|e| {
                        VtCliError::Api(format!("watch_training_events stream failed: {}", e))
                    })? {
                        let ev = msg.to_owned_message();
                        println!(
                            "{} [{}] {} progress={:.1} epoch={}/{}",
                            ev.timestamp,
                            ev.r#type,
                            ev.message.as_deref().unwrap_or(""),
                            ev.progress.unwrap_or(0.0),
                            ev.current_epoch.unwrap_or(0),
                            ev.total_epochs.unwrap_or(0)
                        );
                    }
                } else {
                    let req = WatchEventsRequest {
                        device_id: device_id.clone(),
                        ..Default::default()
                    };
                    let mut stream = client
                        .event_client()?
                        .watch_events(req)
                        .await
                        .map_err(|e| VtCliError::Api(format!("watch_events failed: {}", e)))?;
                    while let Some(msg) = stream.message::<Event>().await.map_err(|e| {
                        VtCliError::Api(format!("watch_events stream failed: {}", e))
                    })? {
                        let ev = msg.to_owned_message();
                        println!(
                            "{} [{}] {}",
                            ev.timestamp,
                            ev.r#type,
                            ev.data.as_deref().unwrap_or("")
                        );
                    }
                }
            }
        }
        Ok(())
    }
}
