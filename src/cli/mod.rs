mod auth;
mod auth_ops;
mod clip;
pub mod completions;
mod config;
mod dataset;
mod device;
mod eval;
mod event;
mod infer;
pub mod jobs;
mod labeling;
mod metrics;
mod model;
mod ocr;
mod pipeline;
mod preprocess;
mod sam;
mod stream;
mod train;
mod tune;
mod upload;
mod version;
mod video;
pub mod workflow;

use crate::api::connect_client::VTClient;
use crate::api::InferenceClient;
use crate::config::Settings;
use crate::error::Result;
use clap::{CommandFactory, Parser, Subcommand};

/// Build a VT backend client from the CLI settings (shared by vt_client-backed subcommands).
pub fn vt_client(settings: &Settings) -> Result<VTClient> {
    VTClient::from_server(
        &settings.get_server()?,
        settings.get_token().ok().as_deref(),
    )
}

pub use auth::*;
pub use auth_ops::AuthAdminCommands;
pub use clip::ClipCommands;
pub use config::ConfigCommands;
pub use dataset::{DatasetCommands, VersionCommands as DatasetVersionCommands};
pub use device::DeviceCommands;
pub use eval::EvalCommands;
pub use event::EventCommands;
pub use infer::InferCommands;
pub use labeling::LabelingCommands;
pub use metrics::MetricsCommands;
pub use model::ModelCommands;
pub use ocr::OcrCommands;
pub use pipeline::PipelineCommands;
pub use preprocess::PreprocessCommands;
pub use sam::SamCommands;
pub use stream::StreamCommands;
pub use train::TrainCommands;
pub use tune::TuneCommands;
pub use upload::UploadCommands;
pub use version::VersionCommands;
pub use video::VideoCommands;
pub use workflow::WorkflowCommands;

#[derive(Parser)]
#[command(name = "vt-cli")]
#[command(about = "CLI tool for VT machine learning training platform", long_about = None)]
#[command(version)]
pub struct Cli {
    /// Output format for list commands (overrides VT_OUTPUT_FORMAT and config)
    // Same-id `output` args elsewhere (dataset import/upload/precheck,
    // version download) must keep this value type: clap copies matched
    // values across levels by id, and a type mismatch panics at parse.
    #[arg(long, global = true)]
    output: Option<String>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Authentication management
    #[command(subcommand)]
    Auth(auth::AuthCommands),
    /// Manage local CLI configuration
    Config {
        #[command(subcommand)]
        command: ConfigCommands,
    },
    /// Edge device management
    Device {
        #[command(subcommand)]
        command: DeviceCommands,
    },
    /// Real-time event streaming
    Event {
        #[command(subcommand)]
        command: EventCommands,
    },
    /// Labeling tasks, labels, images, auto-annotate
    Labeling {
        #[command(subcommand)]
        command: LabelingCommands,
    },
    /// Training metrics queries
    Metrics {
        #[command(subcommand)]
        command: MetricsCommands,
    },
    /// Model management
    Model {
        #[command(subcommand)]
        command: ModelCommands,
    },
    /// Dataset management
    Dataset {
        #[command(subcommand)]
        command: DatasetCommands,
    },
    /// Training management
    Train {
        #[command(subcommand)]
        command: TrainCommands,
    },
    /// Version management
    Version {
        #[command(subcommand)]
        command: VersionCommands,
    },
    /// Requirement-to-plan pipelines
    Pipeline {
        #[command(subcommand)]
        command: PipelineCommands,
    },
    /// Run inference on images
    Infer {
        /// Inference server base URL (overrides config)
        #[arg(short, long, global = true)]
        url: Option<String>,

        #[command(subcommand)]
        command: InferCommands,
    },
    /// Evaluation management
    Eval {
        #[command(subcommand)]
        command: EvalCommands,
    },
    /// Threshold tuning management
    Tune {
        #[command(subcommand)]
        command: TuneCommands,
    },
    /// Video stream management
    Stream {
        #[command(subcommand)]
        command: StreamCommands,
    },
    /// CLIP embedding and comparison
    Clip {
        #[command(subcommand)]
        command: ClipCommands,
    },
    /// SAM segmentation
    Sam {
        #[command(subcommand)]
        command: SamCommands,
    },
    /// OCR recognition
    Ocr {
        #[command(subcommand)]
        command: OcrCommands,
    },
    /// Video understanding (ask, summarize, memory)
    Video {
        #[command(subcommand)]
        command: VideoCommands,
    },
    /// Workflow execution
    Workflow {
        #[command(subcommand)]
        command: WorkflowCommands,
    },
    /// Preprocessing task management
    Preprocess {
        #[command(subcommand)]
        command: PreprocessCommands,
    },
    /// File upload, chunk merge, import
    Upload {
        #[command(subcommand)]
        command: UploadCommands,
    },
    /// Generate shell completion scripts
    Completions {
        /// Shell to generate completions for
        #[arg(long, value_enum)]
        shell: clap_complete::Shell,
    },
    /// Print the roff man page
    Manpage,
}

impl Cli {
    pub async fn run(&self) -> Result<()> {
        crate::output::init_output(self.output.as_deref());
        match &self.command {
            Commands::Auth(cmd) => cmd.run().await,
            Commands::Config { command } => command.run().await,
            Commands::Device { command } => command.run().await,
            Commands::Event { command } => command.run().await,
            Commands::Labeling { command } => command.run().await,
            Commands::Metrics { command } => command.run().await,
            Commands::Model { command } => command.run().await,
            Commands::Dataset { command } => command.run().await,
            Commands::Train { command } => command.run().await,
            Commands::Version { command } => command.run().await,
            Commands::Pipeline { command } => command.run().await,
            Commands::Infer { command, url } => command.run(url.as_deref()).await,
            Commands::Eval { command } => command.run().await,
            Commands::Tune { command } => command.run().await,
            Commands::Stream { command } => command.run().await,
            Commands::Clip { command } => {
                let settings = Settings::new()?;
                let server = settings.get_inference_server()?;
                let client =
                    InferenceClient::new(&server, settings.get_inference_api_key().as_deref());
                command.run(&client).await
            }
            Commands::Sam { command } => {
                let settings = Settings::new()?;
                let server = settings.get_inference_server()?;
                let client =
                    InferenceClient::new(&server, settings.get_inference_api_key().as_deref());
                command.run(&client).await
            }
            Commands::Ocr { command } => {
                let settings = Settings::new()?;
                let server = settings.get_inference_server()?;
                let client =
                    InferenceClient::new(&server, settings.get_inference_api_key().as_deref());
                command.run(&client).await
            }
            Commands::Video { command } => {
                let settings = Settings::new()?;
                let server = settings.get_inference_server()?;
                let client =
                    InferenceClient::new(&server, settings.get_inference_api_key().as_deref());
                command.run(&client).await
            }
            Commands::Workflow { command } => command.run().await,
            Commands::Preprocess { command } => command.run().await,
            Commands::Upload { command } => command.run().await,
            Commands::Completions { shell } => {
                // clap_complete's bash/powershell/elvish scripts start with a
                // blank line; strip leading newlines so `source <(...)` and
                // piped consumers get clean output.
                let mut buf = Vec::new();
                completions::emit_registration(*shell, &mut buf)?;
                let script = String::from_utf8_lossy(&buf);
                use std::io::Write as _;
                std::io::stdout()
                    .lock()
                    .write_all(script.trim_start_matches(['\n', '\r']).as_bytes())?;
                Ok(())
            }
            Commands::Manpage => {
                // `vt-cli manpage | head -1` closes the pipe early; that must
                // not surface as an error.
                let mut out = std::io::stdout().lock();
                if let Err(e) = clap_mangen::Man::new(Cli::command()).render(&mut out) {
                    if e.kind() != std::io::ErrorKind::BrokenPipe {
                        return Err(e.into());
                    }
                }
                Ok(())
            }
        }
    }
}
