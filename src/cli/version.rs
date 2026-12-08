use crate::api::connect_client::VTClient;
use crate::api::{CreateVersionRequest, VersionApi, VersionFilter};
use crate::config::Settings;
use crate::error::Result;
use clap::Subcommand;
use colored::Colorize;
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum VersionCommands {
    /// Create a new version
    Create {
        /// Model ID
        #[arg(short, long)]
        model: String,

        /// Version description
        #[arg(short, long, default_value = "")]
        description: String,
    },

    /// List versions for a model
    List {
        /// Model ID
        #[arg(short, long)]
        model: String,

        /// Page number
        #[arg(short, long, default_value = "1")]
        page: u32,

        /// Page size
        #[arg(long, default_value = "20")]
        page_size: u32,
    },

    /// Get version details
    Get {
        /// Model ID
        #[arg(short, long)]
        model: String,

        /// Version ID
        id: String,
    },

    /// Release a version
    Release {
        /// Version ID
        id: String,
    },

    /// Download a model version
    Download {
        /// Version ID
        id: String,

        /// Output path
        // String (not PathBuf): shares the global `output` arg id; a value
        // type mismatch with Cli.output would panic at parse.
        #[arg(short, long, default_value = ".")]
        output: String,
    },
}

impl VersionCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let server = settings.get_server()?;
        let token = settings.get_token().ok();
        let client = VTClient::from_server(&server, token.as_deref())?;

        match self {
            VersionCommands::Create { model, description } => {
                self.create(&client, model, description).await
            }
            VersionCommands::List {
                model,
                page,
                page_size,
            } => self.list(&client, model, *page, *page_size).await,
            VersionCommands::Get { model, id } => self.get(&client, model, id).await,
            VersionCommands::Release { id } => self.release(&client, id).await,
            VersionCommands::Download { id, output } => {
                self.download(&client, id, &PathBuf::from(output)).await
            }
        }
    }

    async fn create(&self, client: &VTClient, model_id: &str, description: &str) -> Result<()> {
        let req = CreateVersionRequest {
            description: if description.is_empty() {
                None
            } else {
                Some(description.to_string())
            },
        };

        eprintln!("Creating version for model {}...", model_id);
        let version = VersionApi::create(client, model_id, req).await?;

        eprintln!("{} Version created successfully!", "✓".green());
        println!("  ID: {}", version.id);
        println!("  Version: {}", version.version);

        Ok(())
    }

    async fn list(
        &self,
        client: &VTClient,
        model_id: &str,
        page: u32,
        page_size: u32,
    ) -> Result<()> {
        let filter = VersionFilter {
            page: Some(page),
            page_size: Some(page_size),
            ..Default::default()
        };

        let result = VersionApi::list(client, model_id, filter).await?;

        if result.versions.is_empty() {
            eprintln!("No versions found for model {}.", model_id);
            return Ok(());
        }

        let total_pages = result.total.div_ceil(page_size).max(1);
        eprintln!(
            "Versions for model {} (page {} of {}):",
            model_id, page, total_pages
        );
        crate::output::print_list(&result.versions, crate::output::output_format());

        Ok(())
    }

    async fn get(&self, client: &VTClient, model_id: &str, version_id: &str) -> Result<()> {
        let version = VersionApi::get(client, model_id, version_id).await?;

        println!("Version Details:");
        println!("  ID: {}", version.id);
        println!("  Model: {}", version.model_id);
        println!("  Version: {}", version.version);
        println!(
            "  State: {}",
            crate::api::version_state_to_string(version.state)
        );
        println!("  Description: {}", version.description.unwrap_or_default());
        println!(
            "  Created: {}",
            version
                .created_at
                .map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string())
                .unwrap_or_else(|| "-".to_string())
        );

        if let Some(released) = version.released_at {
            println!("  Released: {}", released.format("%Y-%m-%d %H:%M:%S"));
        }

        if let Some(metrics) = version.metrics {
            println!("\n  Metrics:");
            if let Some(loss) = metrics.loss {
                println!("    Loss: {:.4}", loss);
            }
            if let Some(acc) = metrics.accuracy {
                println!("    Accuracy: {:.4}", acc);
            }
        }

        Ok(())
    }

    async fn release(&self, client: &VTClient, id: &str) -> Result<()> {
        VersionApi::release(client, id).await?;
        eprintln!("{} Version released successfully!", "✓".green());

        Ok(())
    }

    async fn download(&self, client: &VTClient, id: &str, output: &PathBuf) -> Result<()> {
        eprintln!("Downloading version {} to {:?}...", id, output);
        VersionApi::download(client, id, output.as_path()).await?;
        eprintln!("{} Version downloaded successfully!", "✓".green());

        Ok(())
    }
}
