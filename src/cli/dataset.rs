use crate::api::connect_client::VTClient;
use crate::api::{DatasetApi, DatasetFilter};
use crate::config::Settings;
use crate::error::Result;
use crate::preimport::{self, NormalizeReport};
use clap::Subcommand;
use colored::Colorize;
use std::path::PathBuf;

/// Dataset label type; converted to the backend's numeric code at the API
/// boundary (detection=0→1200, classification=1→1100, segmentation=2→1300
/// — the mapping lives in `DatasetApi::create`).
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum LabelType {
    Detection,
    Classification,
    Segmentation,
}

impl LabelType {
    pub fn code(self) -> i32 {
        match self {
            Self::Detection => 0,
            Self::Classification => 1,
            Self::Segmentation => 2,
        }
    }
}

/// Dataset scene type (other=0, indoor=1, outdoor=2 — backend wire values).
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum Scene {
    Other,
    Indoor,
    Outdoor,
}

impl Scene {
    pub fn code(self) -> i32 {
        match self {
            Self::Other => 0,
            Self::Indoor => 1,
            Self::Outdoor => 2,
        }
    }
}

#[derive(Subcommand)]
pub enum DatasetCommands {
    /// Create a new dataset
    Create {
        /// Dataset name
        #[arg(short, long)]
        name: String,

        /// Scene type
        #[arg(short, long, default_value = "other")]
        scene: Scene,

        /// Label type
        #[arg(short, long, default_value = "detection")]
        label_type: LabelType,

        /// Description
        #[arg(short, long)]
        description: Option<String>,
    },

    /// Import data into a dataset version
    Import {
        /// Dataset ID
        #[arg(short, long)]
        dataset: String,

        /// Version (label task) ID
        #[arg(short, long)]
        version: String,

        /// Path to dataset file (ZIP) or, with --precheck, an exported dataset
        /// directory
        #[arg(short, long)]
        path: PathBuf,

        /// Pre-check and normalize the source into the backend's import layout
        /// (drops root manifest.json for classification exports, validates
        /// YOLO labels for detection) before uploading
        #[arg(long)]
        precheck: bool,

        /// With --precheck: write the normalized archive to this path instead
        /// of a temporary file
        // String (not PathBuf): shares the global `output` arg id; a value
        // type mismatch with Cli.output would panic at parse.
        #[arg(long)]
        output: Option<String>,
    },

    /// Upload a dataset (convenience: create + version + import in one step)
    Upload {
        /// Path to dataset file or directory
        #[arg(short, long)]
        path: PathBuf,

        /// Dataset name (defaults to filename)
        #[arg(short, long)]
        name: Option<String>,

        /// Pre-check and normalize the source before uploading; derives the
        /// dataset label type from the detected layout unless --label-type is
        /// given
        #[arg(long)]
        precheck: bool,

        /// Label type used at dataset creation; with --precheck it overrides
        /// auto-detection
        #[arg(long)]
        label_type: Option<LabelType>,

        /// Scene type
        #[arg(short, long, default_value = "other")]
        scene: Scene,

        /// With --precheck: write the normalized archive to this path instead
        /// of a temporary file
        // Same as Import: String to match the global `output` arg id.
        #[arg(long)]
        output: Option<String>,
    },

    /// Pre-check an exported dataset without importing: detect its type,
    /// validate/normalize it, and write a conforming archive
    Precheck {
        /// Path to an exported dataset directory
        #[arg(short, long)]
        path: PathBuf,

        /// Output .zip path for the normalized archive (defaults to a
        /// temporary file whose path is printed)
        // Same as Import: String to match the global `output` arg id.
        #[arg(short, long)]
        output: Option<String>,
    },

    /// List datasets
    List {
        /// Page number
        #[arg(short, long, default_value = "1")]
        page: u32,

        /// Page size
        #[arg(long, default_value = "20")]
        page_size: u32,

        /// Filter by name
        #[arg(short, long)]
        name: Option<String>,
    },

    /// Get dataset details
    Get {
        /// Dataset ID
        id: String,
    },

    /// Delete a dataset
    Delete {
        /// Dataset ID
        id: String,
        /// Skip confirmation (required in non-interactive sessions)
        #[arg(short = 'y', long)]
        yes: bool,
    },

    /// Update a dataset's name/description
    Update {
        /// Dataset ID
        dataset_id: String,
        /// New name
        #[arg(long)]
        name: Option<String>,
        /// New description
        #[arg(long)]
        description: Option<String>,
    },

    /// Export a dataset, print the download URL
    Export {
        /// Dataset ID
        dataset_id: String,
        /// Version ID to export (defaults to latest)
        #[arg(long)]
        version_id: Option<String>,
        /// Export format
        #[arg(long)]
        format: Option<String>,
    },

    /// Deprecated: use `dataset version release` (hidden)
    #[command(hide = true)]
    ReleaseVersion {
        /// Dataset ID
        #[arg(short, long)]
        dataset_id: String,
        /// Version ID
        #[arg(short, long)]
        version_id: String,
    },

    /// Start auto-labeling a dataset with a model
    AutoLabel {
        /// Dataset ID
        dataset_id: String,
        /// Model ID to run
        #[arg(long)]
        model_id: String,
    },

    /// Stop auto-labeling a dataset
    StopAutoLabel {
        /// Dataset ID
        dataset_id: String,
    },

    /// Dataset version management
    Version {
        #[command(subcommand)]
        command: VersionCommands,
    },
}

#[derive(Subcommand)]
pub enum VersionCommands {
    /// Create a new version in a dataset
    Create {
        /// Dataset ID
        #[arg(short, long)]
        dataset: String,

        /// Version name
        #[arg(short, long, default_value = "v1")]
        name: String,

        /// Version description
        #[arg(short = 'D', long)]
        description: Option<String>,
    },

    /// Show details of a dataset version
    Get {
        /// Dataset ID
        dataset: String,
        /// Version ID
        version: String,
    },

    /// Delete a dataset version (warns when the version is released)
    Delete {
        /// Dataset ID
        dataset: String,
        /// Version ID
        version: String,
        /// Skip confirmation (required in non-interactive sessions)
        #[arg(short = 'y', long)]
        yes: bool,
    },

    /// Release a dataset version
    Release {
        /// Dataset ID
        dataset: String,
        /// Version ID
        version: String,
    },

    /// List versions of a dataset
    List {
        /// Dataset ID
        #[arg(short, long)]
        dataset: String,

        /// Page number
        #[arg(short, long, default_value = "1")]
        page: u32,

        /// Page size
        #[arg(long, default_value = "20")]
        page_size: u32,
    },
}

impl DatasetCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let server = settings.get_server()?;
        let token = settings.get_token().ok();
        let client = VTClient::from_server(&server, token.as_deref())?;

        match self {
            DatasetCommands::Create {
                name,
                scene,
                label_type,
                description,
            } => {
                self.create(
                    &client,
                    name,
                    scene.code(),
                    label_type.code(),
                    description.as_deref(),
                )
                .await
            }
            DatasetCommands::Import {
                dataset,
                version,
                path,
                precheck,
                output,
            } => {
                let output = output.as_deref().map(PathBuf::from);
                self.import(
                    &client,
                    dataset,
                    version,
                    path,
                    *precheck,
                    output.as_deref(),
                )
                .await
            }
            DatasetCommands::Upload {
                path,
                name,
                precheck,
                label_type,
                scene,
                output,
            } => {
                let output = output.as_deref().map(PathBuf::from);
                self.upload(
                    &client,
                    path,
                    name.as_deref(),
                    *precheck,
                    *label_type,
                    scene.code(),
                    output.as_deref(),
                )
                .await
            }
            DatasetCommands::Precheck { path, output } => {
                let output = output.as_deref().map(PathBuf::from);
                self.precheck(path, output.as_deref()).await
            }
            DatasetCommands::List {
                page,
                page_size,
                name,
            } => self.list(&client, *page, *page_size, name.as_deref()).await,
            DatasetCommands::Get { id } => self.get(&client, id).await,
            DatasetCommands::Delete { id, yes } => self.delete(&client, id, *yes).await,
            DatasetCommands::Update {
                dataset_id,
                name,
                description,
            } => {
                let r: serde_json::Value = client.unary_call("vt.service.v1.DatasetService", "UpdateDataset", &serde_json::json!({ "datasetId": dataset_id, "name": name, "description": description })).await?;
                println!("{}", r["message"]);
                Ok(())
            }
            DatasetCommands::Export {
                dataset_id,
                version_id,
                format,
            } => {
                let r: serde_json::Value = client.unary_call("vt.service.v1.DatasetService", "ExportDataset", &serde_json::json!({ "datasetId": dataset_id, "versionId": version_id, "format": format })).await?;
                // The backend returns an origin-relative URL (browsers resolve it
                // against their own origin; see service file_utils.generate_file_url).
                // Resolve relative URLs against the server base URL, same as
                // api/version.rs DownloadVersion.
                let download_url = r["downloadUrl"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                let full_url = if download_url.starts_with('/') {
                    format!(
                        "{}{}",
                        client.base_url().trim_end_matches('/'),
                        download_url
                    )
                } else {
                    download_url
                };
                println!("{}", full_url);
                Ok(())
            }
            DatasetCommands::ReleaseVersion {
                dataset_id,
                version_id,
            } => {
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.DatasetService",
                        "ReleaseVersion",
                        &serde_json::json!({ "datasetId": dataset_id, "versionId": version_id }),
                    )
                    .await?;
                println!("{}", r["message"]);
                Ok(())
            }
            DatasetCommands::AutoLabel {
                dataset_id,
                model_id,
            } => {
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.DatasetService",
                        "StartAutoLabel",
                        &serde_json::json!({ "datasetId": dataset_id, "modelId": model_id }),
                    )
                    .await?;
                println!("auto-label started: task {}", r["taskId"]);
                Ok(())
            }
            DatasetCommands::StopAutoLabel { dataset_id } => {
                let _: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.DatasetService",
                        "StopAutoLabel",
                        &serde_json::json!({ "datasetId": dataset_id }),
                    )
                    .await?;
                println!("auto-label stopped");
                Ok(())
            }
            DatasetCommands::Version { command } => command.run(&client).await,
        }
    }

    async fn create(
        &self,
        client: &VTClient,
        name: &str,
        scene: i32,
        label_type: i32,
        description: Option<&str>,
    ) -> Result<()> {
        // Short-hand label types (0=detection, 1=classification,
        // 2=segmentation) are mapped to the backend's 1200/1100/1300 codes in
        // DatasetApi::create.
        eprintln!("Creating dataset '{}'...", name);
        let dataset_id = DatasetApi::create(client, name, scene, label_type, description).await?;
        eprintln!("{} Dataset created successfully!", "✓".green());
        println!("  ID: {}", dataset_id);
        println!("  Name: {}", name);
        Ok(())
    }

    async fn import(
        &self,
        client: &VTClient,
        dataset_id: &str,
        version_id: &str,
        path: &PathBuf,
        precheck: bool,
        output: Option<&std::path::Path>,
    ) -> Result<()> {
        if !path.exists() {
            return Err(crate::error::VtCliError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("Path not found: {:?}", path),
            )));
        }

        if precheck {
            if !path.is_dir() {
                return Err(crate::error::VtCliError::Api(format!(
                    "--precheck expects an exported dataset directory, got file: {:?}",
                    path
                )));
            }
            let (zip_path, report) = prepare_normalized_zip(path, output)?;
            print_report(&report, &zip_path);
            let result = DatasetApi::import(client, dataset_id, version_id, &zip_path).await;
            if output.is_none() {
                let _ = std::fs::remove_file(&zip_path);
            }
            result?;
        } else {
            eprintln!(
                "Importing data into dataset {} version {}...",
                dataset_id, version_id
            );
            DatasetApi::import(client, dataset_id, version_id, path).await?;
        }
        eprintln!("{} Data imported successfully!", "✓".green());
        Ok(())
    }

    // Flags map 1:1 to CLI options; grouping into a params struct is out of scope.
    #[allow(clippy::too_many_arguments)]
    async fn upload(
        &self,
        client: &VTClient,
        path: &PathBuf,
        name: Option<&str>,
        precheck: bool,
        label_type: Option<LabelType>,
        scene: i32,
        output: Option<&std::path::Path>,
    ) -> Result<()> {
        if !path.exists() {
            return Err(crate::error::VtCliError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("Path not found: {:?}", path),
            )));
        }

        // With --precheck, normalize the source directory into the backend's
        // import layout first, and derive the label type from the detected
        // kind unless the user picked one explicitly.
        let mut effective_label_type = label_type.map(|lt| lt.code()).unwrap_or(0);
        // Dataset name defaults to the source directory name (not the temp
        // archive name) so `upload --precheck` keeps a meaningful name.
        let effective_name = match name {
            Some(n) => Some(n.to_string()),
            None if precheck => path.file_name().map(|n| n.to_string_lossy().into_owned()),
            None => None,
        };
        let mut upload_path = path.clone();
        let mut report: Option<NormalizeReport> = None;

        if precheck {
            if !path.is_dir() {
                return Err(crate::error::VtCliError::Api(format!(
                    "--precheck expects an exported dataset directory, got file: {:?}",
                    path
                )));
            }
            let (zip_path, rep) = prepare_normalized_zip(path, output)?;
            print_report(&rep, &zip_path);
            if label_type.is_none() {
                effective_label_type = rep.kind.label_type();
            }
            report = Some(rep);
            upload_path = zip_path;
        }

        eprintln!("Uploading dataset from {:?}...", upload_path);
        let result = DatasetApi::upload(
            client,
            &upload_path,
            effective_name.as_deref(),
            scene,
            effective_label_type,
        )
        .await;

        if precheck && output.is_none() {
            let _ = std::fs::remove_file(&upload_path);
        }

        let dataset = result?;
        if let Some(rep) = report {
            eprintln!(
                "{} Dataset '{}' created as {}",
                "✓".green(),
                dataset.name,
                rep.kind.as_str()
            );
        }

        eprintln!("{} Dataset uploaded successfully!", "✓".green());
        println!("  ID: {}", dataset.id);
        println!("  Name: {}", dataset.name);

        Ok(())
    }

    async fn precheck(&self, path: &PathBuf, output: Option<&std::path::Path>) -> Result<()> {
        if !path.exists() {
            return Err(crate::error::VtCliError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("Path not found: {:?}", path),
            )));
        }
        if !path.is_dir() {
            return Err(crate::error::VtCliError::Api(format!(
                "precheck expects an exported dataset directory, got file: {:?}",
                path
            )));
        }
        let (zip_path, report) = prepare_normalized_zip(path, output)?;
        print_report(&report, &zip_path);
        if let Some(out) = output {
            eprintln!(
                "{} Normalized archive written to {}",
                "✓".green(),
                out.display()
            );
        } else {
            eprintln!("{} Normalized archive: {}", "✓".green(), zip_path.display());
        }
        Ok(())
    }

    async fn list(
        &self,
        client: &VTClient,
        page: u32,
        page_size: u32,
        name: Option<&str>,
    ) -> Result<()> {
        let filter = DatasetFilter {
            page: Some(page),
            page_size: Some(page_size),
            name: name.map(|s| s.to_string()),
            ..Default::default()
        };

        let result = DatasetApi::list(client, filter).await?;

        if result.data.is_empty()
            && crate::output::output_format() == crate::output::OutputFormat::Table
        {
            eprintln!("No datasets found.");
            return Ok(());
        }

        let total_pages = result.meta.total.div_ceil(page_size).max(1);
        eprintln!("Datasets (page {} of {}):", page, total_pages);
        crate::output::print_list(&result.data, crate::output::output_format());

        Ok(())
    }

    async fn get(&self, client: &VTClient, id: &str) -> Result<()> {
        let dataset = DatasetApi::get(client, id).await?;
        let total_images: i32 = dataset.versions.iter().map(|v| v.image_count).sum();

        println!("Dataset Details:");
        println!("  ID: {}", dataset.id);
        println!("  Name: {}", dataset.name);
        println!("  Images: {}", total_images);
        println!("  Versions: {}", dataset.versions.len());

        Ok(())
    }

    async fn delete(&self, client: &VTClient, id: &str, yes: bool) -> Result<()> {
        crate::output::confirm_destructive(
            &format!("dataset '{id}' (also deletes all of its versions and label data)"),
            yes,
        )?;
        DatasetApi::delete(client, id).await?;
        eprintln!("{} Dataset deleted successfully!", "✓".green());

        Ok(())
    }
}

impl VersionCommands {
    pub async fn run(&self, client: &VTClient) -> Result<()> {
        match self {
            VersionCommands::Create {
                dataset,
                name,
                description,
            } => {
                eprintln!("Creating version '{}' in dataset {}...", name, dataset);
                let version_id = DatasetApi::create_version(client, dataset, name).await?;
                eprintln!("{} Version created successfully!", "✓".green());
                println!("  Dataset ID: {}", dataset);
                println!("  Version ID: {}", version_id);
                println!("  Name: {}", name);
                if let Some(desc) = description {
                    println!("  Description: {}", desc);
                }
                Ok(())
            }
            VersionCommands::Get { dataset, version } => {
                let detail = DatasetApi::get_version(client, dataset, version).await?;
                println!("Version Details:");
                println!("  Dataset ID: {}", detail.dataset_id);
                println!("  Version ID: {}", detail.id);
                println!("  Name: {}", detail.name);
                println!("  Status: {}", detail.status_label());
                if let Some(desc) = &detail.description {
                    println!("  Description: {}", desc);
                }
                println!(
                    "  Images: {} (labeled {})",
                    detail.image_count, detail.labeled_count
                );
                if let Some(path) = detail.storage_path.as_deref() {
                    if !path.is_empty() {
                        println!("  Storage path: {}", path);
                    }
                }
                let fmt = |ts: i64| {
                    chrono::DateTime::from_timestamp(ts, 0)
                        .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
                        .unwrap_or_else(|| "-".to_string())
                };
                println!("  Created: {}", fmt(detail.created_at));
                if detail.audit_user.is_some() || detail.audit_time != 0 {
                    println!(
                        "  Audit: {} / {} at {}{}",
                        detail.audit_user.as_deref().unwrap_or("-"),
                        detail.audit_role.as_deref().unwrap_or("-"),
                        fmt(detail.audit_time),
                        detail
                            .audit_desc
                            .as_deref()
                            .map(|d| format!(" ({d})"))
                            .unwrap_or_default()
                    );
                }
                Ok(())
            }
            VersionCommands::Delete {
                dataset,
                version,
                yes,
            } => {
                let detail = DatasetApi::get_version(client, dataset, version).await?;
                if detail.is_released_version() {
                    eprintln!(
                        "{} Version '{}' is RELEASED; deleting also removes its label data permanently.",
                        "⚠".yellow(),
                        detail.name
                    );
                }
                crate::output::confirm_destructive(
                    &format!(
                        "dataset version '{}' ({}) of dataset {}",
                        detail.name, version, dataset
                    ),
                    *yes,
                )?;
                DatasetApi::delete_version(client, dataset, version).await?;
                eprintln!("{} Version deleted successfully!", "✓".green());
                Ok(())
            }
            VersionCommands::Release { dataset, version } => {
                let _r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.DatasetService",
                        "ReleaseVersion",
                        &serde_json::json!({ "datasetId": dataset, "versionId": version }),
                    )
                    .await?;
                eprintln!("{} Version released successfully!", "✓".green());
                Ok(())
            }
            VersionCommands::List {
                dataset,
                page,
                page_size,
            } => {
                let result = DatasetApi::list_versions(client, dataset, *page, *page_size).await?;

                if result.is_empty() {
                    eprintln!("No versions found for dataset {}.", dataset);
                    return Ok(());
                }

                eprintln!("Versions for dataset {}:", dataset);
                crate::output::print_list(&result, crate::output::output_format());
                Ok(())
            }
        }
    }
}

/// Normalize a source directory into a conforming archive, writing it either
/// to the caller-supplied `output` path or to a temporary file. Returns the
/// archive path and the normalization report.
fn prepare_normalized_zip(
    src: &std::path::Path,
    output: Option<&std::path::Path>,
) -> Result<(std::path::PathBuf, NormalizeReport)> {
    let zip_path = match output {
        Some(out) => out.to_path_buf(),
        None => {
            let name = format!("vt-cli-precheck-{}.zip", uuid::Uuid::new_v4().simple());
            std::env::temp_dir().join(name)
        }
    };
    let report = preimport::normalize_to_zip(src, &zip_path)?;
    Ok((zip_path, report))
}

/// Print the pre-check report to stderr (report) / stdout (archive path).
fn print_report(report: &NormalizeReport, zip_path: &std::path::Path) {
    eprintln!("{} Pre-check report:", "===".cyan());
    eprintln!("  Type:      {}", report.kind.as_str());
    eprintln!("  Images:    {}", report.image_count);
    eprintln!("  Labeled:   {}", report.labeled_count);
    if !report.classes.is_empty() {
        eprintln!("  Classes:   {}", report.classes.join(", "));
    }
    if !report.removed_files.is_empty() {
        eprintln!("  Removed:   {}", report.removed_files.join(", "));
    }
    if !report.warnings.is_empty() {
        eprintln!("  Warnings:");
        for w in &report.warnings {
            eprintln!("    - {w}");
        }
    }
    eprintln!("  Archive:   {}", zip_path.display());
    eprintln!("{}", "===".cyan());
}
