use base64::Engine;
use clap::Subcommand;
use colored::Colorize;
use std::path::{Path, PathBuf};

use crate::api::connect_client::VTClient;
use crate::api::{CreateModelRequest, InferenceClient, ModelApi, ModelFilter, UpdateModelRequest};
use crate::generated::{InferRequest, LoadModelRequest};
use crate::config::Settings;
use crate::error::Result;

/// Convert framework code to string
#[allow(dead_code)]
fn framework_to_string(code: i32) -> String {
    match code {
        0 => "yolo".to_string(),
        1 => "pytorch".to_string(),
        2 => "tensorflow".to_string(),
        _ => format!("framework_{}", code),
    }
}

#[derive(Subcommand)]
pub enum ModelCommands {
    /// List models on VT Server
    List {
        /// Page number
        #[arg(long)]
        page: Option<u32>,

        /// Page size
        #[arg(long)]
        page_size: Option<u32>,

        /// Filter by model type
        #[arg(long)]
        model_type: Option<i32>,

        /// Filter by name
        #[arg(long)]
        name: Option<String>,

        /// Include pretrained models
        #[arg(long)]
        include_pretrained: Option<bool>,
    },

    /// Get model details
    Get {
        /// Model ID
        model_id: String,
    },

    /// Create a new model
    Create {
        /// Model name
        #[arg(long)]
        name: String,

        /// Model type (0=YOLO, 1=PyTorch, 2=TensorFlow)
        #[arg(long)]
        model_type: i32,

        /// Framework
        #[arg(long)]
        framework: Option<String>,

        /// Description
        #[arg(long)]
        description: Option<String>,
    },

    /// Update a model
    Update {
        /// Model ID
        model_id: String,

        /// New name
        #[arg(long)]
        name: Option<String>,

        /// New description
        #[arg(long)]
        description: Option<String>,
    },

    /// Delete a model
    Delete {
        /// Model ID
        model_id: String,
        /// Skip confirmation (required in non-interactive sessions)
        #[arg(short = 'y', long)]
        yes: bool,
    },

    // === Inference Server Model Commands ===
    /// Load a model onto the inference server
    Load {
        /// Path to model directory
        #[arg(short, long)]
        path: PathBuf,

        /// Optional model ID override
        #[arg(long)]
        model_id: Option<String>,

        /// Confidence threshold
        #[arg(long)]
        conf_threshold: Option<f32>,

        /// IoU threshold
        #[arg(long)]
        iou_threshold: Option<f32>,
    },

    /// Load a model from URL onto the inference server
    LoadUrl {
        /// URL to download model from
        url: String,

        /// Optional model ID override
        #[arg(long)]
        model_id: Option<String>,

        /// Optional checksum
        #[arg(long)]
        checksum: Option<String>,
    },

    /// Unload a model from the inference server
    Unload {
        /// Model ID to unload
        model_id: String,
    },

    /// Reload a model on the inference server
    Reload {
        /// Model ID to reload
        model_id: String,
    },

    /// Get model status on inference server
    Status {
        /// Model ID
        model_id: String,
    },

    /// List models loaded on inference server
    ServerList,

    /// Deploy a trained VT model version directly onto the inference server
    /// (LoadFromVTServer — the inference server pulls model.onnx+labels.txt
    /// from the VT backend, ADR-0004)
    Deploy {
        /// Version ID to deploy (must be a completed trained version)
        version_id: String,
        /// Optional model-id override (registered id on the inference side)
        #[arg(long)]
        model_id: Option<String>,
        /// After deploying, run one inference against this image and report
        #[arg(long)]
        verify: Option<PathBuf>,
    },

    // === Meta / versions / reviews / training info (VT Server) ===
    /// List pretrained models available on VT Server
    Pretrained,

    /// List supported model types
    SupportedTypes,

    /// List data expansion options (filter by model type)
    DataExpansions {
        /// Model type filter (1100 classify / 1200 detect / 1300 segment)
        #[arg(long)]
        model_type: Option<i32>,
    },

    /// List deploy mode options (filter by model type)
    DeployModes {
        /// Model type filter (1100 classify / 1200 detect / 1300 segment)
        #[arg(long)]
        model_type: Option<i32>,
    },

    /// List idle GPUs on VT Server
    IdleGpus,

    /// Show VT Server resource monitor (GPUs/CPU/memory/disk)
    Resources,

    /// List versions of a model
    Versions {
        /// Model ID
        model_id: String,
    },

    /// Get detailed model version info
    GetVersion {
        /// Model ID
        model_id: String,
        /// Version ID
        version_id: String,
    },

    /// Release a model version
    ReleaseVersion {
        /// Version ID
        version_id: String,
    },

    /// Approve or reject a version release
    ApproveVersion {
        /// Version ID
        version_id: String,
        /// Approve (default true)
        #[arg(long)]
        approved: Option<bool>,
        /// Review comment
        #[arg(long)]
        comment: Option<String>,
    },

    /// Delete a model version
    DeleteVersion {
        /// Model ID
        model_id: String,
        /// Version ID
        version_id: String,
        /// Skip confirmation (required in non-interactive sessions)
        #[arg(short = 'y', long)]
        yes: bool,
    },

    /// Get download URL for a version SDK/package
    DownloadSdk {
        /// Version ID
        version_id: String,
        /// Download type (default "tarpath")
        #[arg(long)]
        download_type: Option<String>,
    },

    /// Get training info for a model version
    TrainingInfo {
        /// Model ID
        model_id: String,
        /// Version ID
        #[arg(long)]
        version_id: String,
    },

    /// Get training errors for a model version
    TrainingErrors {
        /// Model ID
        model_id: String,
        /// Version ID
        #[arg(long)]
        version_id: String,
    },

    /// Get training curve data for a model version
    TrainingCurve {
        /// Model ID
        model_id: String,
        /// Version ID
        #[arg(long)]
        version_id: String,
    },

    /// List reviews for a model version
    Reviews {
        /// Model ID
        model_id: String,
        /// Version ID
        version_id: String,
    },

    /// Compare model versions (chart data)
    CompareVersions {
        /// Model ID
        model_id: String,
        /// Comma-separated version IDs to compare
        compare_version_id: String,
    },

    /// Get auto-annotation class labels for a model
    ModelLabels {
        /// Model ID
        model_id: String,
    },

    /// Verify a model version with test data
    VerifyVersion {
        /// Model ID
        model_id: String,
        /// Version ID
        version_id: String,
        /// Path to a test image file (sent base64-encoded)
        #[arg(long)]
        test_data: PathBuf,
    },
}

impl ModelCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;

        match self {
            // Backend VT Server commands
            ModelCommands::List {
                page,
                page_size,
                model_type,
                name,
                include_pretrained,
            } => {
                let client = crate::cli::vt_client(&settings)?;
                self.list_models(
                    &client,
                    *page,
                    *page_size,
                    *model_type,
                    name.as_deref(),
                    *include_pretrained,
                )
                .await
            }
            ModelCommands::Get { model_id } => {
                let client = crate::cli::vt_client(&settings)?;
                self.get_model(&client, model_id).await
            }
            ModelCommands::Create {
                name,
                model_type,
                framework,
                description,
            } => {
                let client = crate::cli::vt_client(&settings)?;
                self.create_model(
                    &client,
                    name,
                    *model_type,
                    framework.as_deref(),
                    description.as_deref(),
                )
                .await
            }
            ModelCommands::Update {
                model_id,
                name,
                description,
            } => {
                let client = crate::cli::vt_client(&settings)?;
                self.update_model(&client, model_id, name.as_deref(), description.as_deref())
                    .await
            }
            ModelCommands::Delete { model_id, yes } => {
                crate::output::confirm_destructive(&format!("model '{model_id}'"), *yes)?;
                let client = crate::cli::vt_client(&settings)?;
                self.delete_model(&client, model_id).await
            }

            // Inference server commands
            ModelCommands::Load {
                path,
                model_id,
                conf_threshold,
                iou_threshold,
            } => {
                let server = settings.get_inference_server()?;
                let client =
                    InferenceClient::new(&server, settings.get_inference_api_key().as_deref());
                self.load_model(
                    &client,
                    path,
                    model_id.as_deref(),
                    *conf_threshold,
                    *iou_threshold,
                )
                .await
            }
            ModelCommands::LoadUrl {
                url,
                model_id,
                checksum,
            } => {
                let server = settings.get_inference_server()?;
                let client =
                    InferenceClient::new(&server, settings.get_inference_api_key().as_deref());
                self.load_from_url(&client, url, model_id.as_deref(), checksum.as_deref())
                    .await
            }
            ModelCommands::Unload { model_id } => {
                let server = settings.get_inference_server()?;
                let client =
                    InferenceClient::new(&server, settings.get_inference_api_key().as_deref());
                self.unload_model(&client, model_id).await
            }
            ModelCommands::Reload { model_id } => {
                let server = settings.get_inference_server()?;
                let client =
                    InferenceClient::new(&server, settings.get_inference_api_key().as_deref());
                self.reload_model(&client, model_id).await
            }
            ModelCommands::Status { model_id } => {
                let server = settings.get_inference_server()?;
                let client =
                    InferenceClient::new(&server, settings.get_inference_api_key().as_deref());
                self.model_status(&client, model_id).await
            }
            ModelCommands::ServerList => {
                let server = settings.get_inference_server()?;
                let client =
                    InferenceClient::new(&server, settings.get_inference_api_key().as_deref());
                self.list_server_models(&client).await
            }
            ModelCommands::Deploy { version_id, model_id, verify } => {
                let server = settings.get_inference_server()?;
                let client = InferenceClient::new(&server, settings.get_inference_api_key().as_deref());
                self.deploy_version(&client, version_id, model_id.as_deref(), verify.as_deref()).await
            }

            // Meta / versions / reviews / training info commands
            ModelCommands::Pretrained => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.ModelService",
                        "GetPretrainedModels",
                        &serde_json::json!({}),
                    )
                    .await?;
                for m in r["data"].as_array().unwrap_or(&vec![]) {
                    println!("{} {} {}", m["name"], m["type"], m["framework"]);
                }
                Ok(())
            }
            ModelCommands::SupportedTypes => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.ModelService",
                        "GetSupportedTypes",
                        &serde_json::json!({}),
                    )
                    .await?;
                for t in r["data"].as_array().unwrap_or(&vec![]) {
                    println!("{} {}", t["code"], t["name"]);
                }
                Ok(())
            }
            ModelCommands::DataExpansions { model_type } => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.ModelService",
                        "GetDataExpansions",
                        &serde_json::json!({ "modeltype": model_type }),
                    )
                    .await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["data"]);
                    return Ok(());
                }
                for d in r["data"].as_array().unwrap_or(&vec![]) {
                    println!("{}", d["name"]);
                }
                Ok(())
            }
            ModelCommands::DeployModes { model_type } => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.ModelService",
                        "GetDeployModes",
                        &serde_json::json!({ "modeltype": model_type }),
                    )
                    .await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["data"]);
                    return Ok(());
                }
                for d in r["data"].as_array().unwrap_or(&vec![]) {
                    println!("{}", d["name"]);
                }
                Ok(())
            }
            ModelCommands::IdleGpus => {
                let client = crate::cli::vt_client(&settings)?;
                let gpus = ModelApi::get_idle_gpus(&client).await?;
                for g in &gpus {
                    println!(
                        "{} {} mem={}/{} {}",
                        g.id,
                        g.name,
                        g.memory_used,
                        g.memory_total,
                        g.status.as_deref().unwrap_or("")
                    );
                }
                Ok(())
            }
            ModelCommands::Resources => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.ModelService",
                        "GetResourcesMonitor",
                        &serde_json::json!({}),
                    )
                    .await?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r["data"]).unwrap_or_default()
                );
                Ok(())
            }
            ModelCommands::Versions { model_id } => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.ModelService",
                        "GetModelVersions",
                        &serde_json::json!({ "modelId": model_id }),
                    )
                    .await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["data"]);
                    return Ok(());
                }
                for v in r["data"].as_array().unwrap_or(&vec![]) {
                    println!("{} {} status={}", v["id"], v["version"], v["status"]);
                }
                Ok(())
            }
            ModelCommands::GetVersion {
                model_id,
                version_id,
            } => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.ModelService",
                        "GetVersion",
                        &serde_json::json!({ "modelId": model_id, "versionId": version_id }),
                    )
                    .await?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r["data"]).unwrap_or_default()
                );
                Ok(())
            }
            ModelCommands::ReleaseVersion { version_id } => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.ModelService",
                        "ReleaseVersion",
                        &serde_json::json!({ "versionId": version_id }),
                    )
                    .await?;
                println!("{}", r["message"]);
                Ok(())
            }
            ModelCommands::ApproveVersion {
                version_id,
                approved,
                comment,
            } => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client.unary_call("vt.service.v1.ModelService", "ApproveVersion", &serde_json::json!({ "versionId": version_id, "approved": approved, "comment": comment })).await?;
                println!("{}", r["message"]);
                Ok(())
            }
            ModelCommands::DeleteVersion {
                model_id,
                version_id,
                yes,
            } => {
                crate::output::confirm_destructive(
                    &format!("model version '{version_id}' of model '{model_id}'"),
                    *yes,
                )?;
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.ModelService",
                        "DeleteVersion",
                        &serde_json::json!({ "modelId": model_id, "versionIds": [version_id] }),
                    )
                    .await?;
                println!("{}", r["message"]);
                Ok(())
            }
            ModelCommands::DownloadSdk {
                version_id,
                download_type,
            } => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client.unary_call("vt.service.v1.ModelService", "DownloadSdk", &serde_json::json!({ "versionId": version_id, "downloadType": download_type })).await?;
                println!("{}", r["url"]);
                Ok(())
            }
            ModelCommands::TrainingInfo {
                model_id,
                version_id,
            } => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.ModelService",
                        "GetTrainingInfo",
                        &serde_json::json!({ "modelId": model_id, "versionId": version_id }),
                    )
                    .await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["data"]);
                    return Ok(());
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r["data"]).unwrap_or_default()
                );
                Ok(())
            }
            ModelCommands::TrainingErrors {
                model_id,
                version_id,
            } => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.ModelService",
                        "GetTrainingErrors",
                        &serde_json::json!({ "modelId": model_id, "versionId": version_id }),
                    )
                    .await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["errors"]);
                    return Ok(());
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r["errors"]).unwrap_or_default()
                );
                Ok(())
            }
            ModelCommands::TrainingCurve {
                model_id,
                version_id,
            } => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.ModelService",
                        "GetTrainingCurve",
                        &serde_json::json!({ "modelId": model_id, "versionId": version_id }),
                    )
                    .await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["data"]);
                    return Ok(());
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r["data"]).unwrap_or_default()
                );
                Ok(())
            }
            ModelCommands::Reviews {
                model_id,
                version_id,
            } => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.ModelService",
                        "GetVersionReviews",
                        &serde_json::json!({ "modelId": model_id, "versionId": version_id }),
                    )
                    .await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["data"]);
                    return Ok(());
                }
                for j in r["data"].as_array().unwrap_or(&vec![]) {
                    println!(
                        "{} {} rating={} {}",
                        j["id"], j["username"], j["rating"], j["comment"]
                    );
                }
                Ok(())
            }
            ModelCommands::CompareVersions {
                model_id,
                compare_version_id,
            } => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client.unary_call("vt.service.v1.ModelService", "CompareVersions", &serde_json::json!({ "modelId": model_id, "compareVersionId": compare_version_id })).await?;
                println!("{}", r["message"]);
                Ok(())
            }
            ModelCommands::ModelLabels { model_id } => {
                let client = crate::cli::vt_client(&settings)?;
                let r: serde_json::Value = client
                    .unary_call(
                        "vt.service.v1.ModelService",
                        "GetModelLabels",
                        &serde_json::json!({ "modelId": model_id }),
                    )
                    .await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["labels"]);
                    return Ok(());
                }
                for l in r["labels"].as_array().unwrap_or(&vec![]) {
                    println!("{}", l);
                }
                Ok(())
            }
            ModelCommands::VerifyVersion {
                model_id,
                version_id,
                test_data,
            } => {
                let client = crate::cli::vt_client(&settings)?;
                let bytes = std::fs::read(test_data)?;
                let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                let r: serde_json::Value = client.unary_call("vt.service.v1.ModelService", "VerifyVersion", &serde_json::json!({ "modelId": model_id, "versionId": version_id, "testData": b64 })).await?;
                println!("{}", r["message"]);
                Ok(())
            }
        }
    }

    // === Backend VT Server Methods ===

    // Flags map 1:1 to CLI options; grouping into a params struct is out of scope.
    #[allow(clippy::too_many_arguments)]
    async fn list_models(
        &self,
        client: &VTClient,
        page: Option<u32>,
        page_size: Option<u32>,
        model_type: Option<i32>,
        name: Option<&str>,
        include_pretrained: Option<bool>,
    ) -> Result<()> {
        let filter = ModelFilter {
            page,
            page_size,
            model_type,
            name: name.map(|s| s.to_string()),
            include_pretrained,
        };

        let response = ModelApi::list(client, filter).await?;

        if response.models.is_empty()
            && crate::output::output_format() == crate::output::OutputFormat::Table
        {
            eprintln!("No models found.");
        } else {
            eprintln!("Models ({} total):", response.total);
            crate::output::print_list(&response.models, crate::output::output_format());
        }

        Ok(())
    }

    async fn get_model(&self, client: &VTClient, model_id: &str) -> Result<()> {
        let model = ModelApi::get(client, model_id).await?;
        println!("Model Details:");
        println!("  ID: {}", model.id);
        println!("  Name: {}", model.name);
        println!("  Type: {}", model.model_type);
        println!("  Framework: {}", model.framework);
        println!("  Origin: {}", model.origin);
        println!("  State: {}", model.state);
        if let Some(desc) = model.description {
            println!("  Description: {}", desc);
        }
        Ok(())
    }

    async fn create_model(
        &self,
        client: &VTClient,
        name: &str,
        model_type: i32,
        framework: Option<&str>,
        description: Option<&str>,
    ) -> Result<()> {
        let request = CreateModelRequest {
            name: name.to_string(),
            model_type,
            framework: framework.map(|s| s.to_string()),
            description: description.map(|s| s.to_string()),
            ..Default::default()
        };

        let id = ModelApi::create(client, request).await?;
        eprintln!("{} Model created!", "✓".green());
        println!("{}", id);
        Ok(())
    }

    async fn update_model(
        &self,
        client: &VTClient,
        model_id: &str,
        name: Option<&str>,
        description: Option<&str>,
    ) -> Result<()> {
        let request = UpdateModelRequest {
            name: name.map(|s| s.to_string()),
            description: description.map(|s| s.to_string()),
        };

        ModelApi::update(client, model_id, request).await?;
        eprintln!("{} Model updated!", "✓".green());
        println!("{}", model_id);
        Ok(())
    }

    async fn delete_model(&self, client: &VTClient, model_id: &str) -> Result<()> {
        ModelApi::delete(client, model_id).await?;
        eprintln!("{} Model deleted: {}", "✓".green(), model_id);
        Ok(())
    }

    // === Inference Server Methods ===

    async fn load_model(
        &self,
        client: &InferenceClient,
        path: &PathBuf,
        model_id: Option<&str>,
        _conf_threshold: Option<f32>,
        _iou_threshold: Option<f32>,
    ) -> Result<()> {
        use crate::generated::{model_source, ModelSource};
        let source = ModelSource {
            source: Some(model_source::Source::LocalPath(
                path.to_string_lossy().to_string(),
            )),
            ..Default::default()
        };
        let request = LoadModelRequest {
            source: Some(source).into(),
            model_id: model_id.map(|s| s.to_string()),
            ..Default::default()
        };

        eprintln!("Loading model from {:?}...", path);
        let result = client.load_model(&request).await?;

        eprintln!("{} Model loaded!", "✓".green());
        println!("  Model ID: {}", result.model_id);
        println!("  Status: {}", result.status);

        Ok(())
    }

    async fn load_from_url(
        &self,
        client: &InferenceClient,
        url: &str,
        model_id: Option<&str>,
        _checksum: Option<&str>,
    ) -> Result<()> {
        eprintln!("Loading model from {}...", url);

        use crate::generated::{model_source, ModelSource, ModelUrl};
        let source = ModelSource {
            source: Some(model_source::Source::Url(Box::new(ModelUrl {
                url: url.to_string(),
                ..Default::default()
            }))),
            ..Default::default()
        };
        let request = LoadModelRequest {
            source: Some(source).into(),
            model_id: model_id.map(|s| s.to_string()),
            ..Default::default()
        };

        let result = client.load_model(&request).await?;

        eprintln!("{} Model loaded!", "✓".green());
        println!("  Model ID: {}", result.model_id);
        println!("  Status: {}", result.status);

        Ok(())
    }

    async fn unload_model(&self, client: &InferenceClient, model_id: &str) -> Result<()> {
        client.unload_model(model_id).await?;
        eprintln!("{} Model unloaded: {}", "✓".green(), model_id);
        Ok(())
    }

    async fn reload_model(&self, client: &InferenceClient, model_id: &str) -> Result<()> {
        eprintln!("Reloading model {}...", model_id);
        let result = client.reload_model(model_id).await?;
        eprintln!("{} Model reloaded!", "✓".green());
        println!("  Model ID: {}", result.model_id);
        println!("  Status: {}", result.status);
        Ok(())
    }

    async fn model_status(&self, client: &InferenceClient, model_id: &str) -> Result<()> {
        let status = client.get_model_status(model_id).await?;

        println!("Model Status:");
        println!("  ID: {}", status.id);
        println!("  Version: {}", status.version);
        println!("  Type: {}", status.model_type);
        println!("  Status: {}", status.status);
        println!("  Source: {}", status.source);
        if let Some(loaded_at) = status.loaded_at {
            let dt = chrono::DateTime::from_timestamp_millis(loaded_at);
            if let Some(dt) = dt {
                println!("  Loaded at: {}", dt.format("%Y-%m-%d %H:%M:%S UTC"));
            }
        }

        Ok(())
    }

    async fn list_server_models(&self, client: &InferenceClient) -> Result<()> {
        let response = client.list_models().await?;

        #[derive(serde::Serialize, tabled::Tabled)]
        struct ServerModelRow {
            id: String,
            status: String,
            model_type: String,
        }
        let rows: Vec<ServerModelRow> = response
            .models
            .iter()
            .map(|m| ServerModelRow {
                id: m.id.clone(),
                status: m.status.clone(),
                model_type: m.model_type.clone(),
            })
            .collect();

        if rows.is_empty() && crate::output::output_format() == crate::output::OutputFormat::Table {
            eprintln!("No models loaded on inference server.");
            return Ok(());
        }

        // JSON rows stay plain; colored status is kept table-only (tabled has
        // no ANSI support, so colored cells must not go through print_table).
        if crate::output::output_format() == crate::output::OutputFormat::Json {
            crate::output::print_list(&rows, crate::output::OutputFormat::Json);
            return Ok(());
        }

        eprintln!("Loaded Models ({} total):", response.models.len());
        for model in &response.models {
            let status = match model.status.as_str() {
                "ready" => "ready".green(),
                "loading" => "loading".yellow(),
                "error" => "error".red(),
                _ => model.status.as_str().normal(),
            };
            println!("  {}  {}  {}", model.id, status, model.model_type);
        }

        Ok(())
    }

    /// Deploy a trained VT version onto the inference server via
    /// LoadFromVTServer, optionally smoke-verifying with one inference
    /// (ADR-0004). The deploy itself is never retried; rollback is an
    /// explicit `model deploy` of the previous version.
    async fn deploy_version(
        &self,
        client: &InferenceClient,
        version_id: &str,
        model_id: Option<&str>,
        verify_image: Option<&Path>,
    ) -> Result<()> {
        eprintln!("{} Deploying version {} ...", "◎".cyan(), version_id);
        let request = crate::generated::LoadFromVTServerRequest {
            version_id: version_id.to_string(),
            model_id: model_id.map(|s| s.to_string()),
            ..Default::default()
        };
        let result = client.load_from_vt_server(&request).await?;
        println!("  Model ID: {}", result.model_id);
        println!("  Status:   {}", result.status);

        let Some(image_path) = verify_image else {
            return Ok(());
        };

        // Bounded readiness wait before the smoke call; a stuck load is an
        // error the operator sees, not something we silently re-trigger.
        let mut status = result.status.clone();
        for _ in 0..60 {
            if status == "ready" {
                break;
            }
            if status == "error" || status == "failed" {
                return Err(std::io::Error::other(format!(
                    "model {} entered '{}' state during deploy",
                    result.model_id, status
                ))
                .into());
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            status = client.get_model_status(&result.model_id).await?.status;
        }
        if status != "ready" {
            return Err(std::io::Error::other(format!(
                "model {} still '{status}' after 120s",
                result.model_id
            ))
            .into());
        }

        eprintln!("{} Verify: one inference on {}...", "◎".cyan(), image_path.display());
        let image_data = crate::cli::infer::load_image(image_path.to_string_lossy().as_ref()).await?;
        let request = InferRequest {
            model_id: result.model_id.clone(),
            image_data,
            config: None.into(),
            text_prompt: None,
            ..Default::default()
        };
        let response = client.infer(&request).await?;
        let detections = response.results.detections.len();
        println!("  Latency:   {:.0}ms", response.latency_ms);
        println!("  Detections: {}", detections);
        eprintln!(
            "{} Deploy verified (model {}, version {})",
            "✓".green(),
            result.model_id,
            version_id
        );
        println!("{}", serde_json::to_string_pretty(&response.results)?);
        Ok(())
    }
}
