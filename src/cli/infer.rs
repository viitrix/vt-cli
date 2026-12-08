use clap::Subcommand;
use colored::Colorize;
use std::io::{self, Read};
use std::path::Path;
use tabled::Table;

use crate::api::{InferenceClient, MatchMode, ModelResolver};
use crate::config::Settings;
use crate::error::{Result, VtCliError};
use crate::generated::{
    InferConfig, InferRequest, InferStreamRequest, InferStreamResponse, LoadFromUrlRequest,
    LoadFromVTServerRequest, LoadModelRequest, ModelSource, ModelUrl,
};
use crate::model_source::ModelCache;

#[derive(Subcommand)]
pub enum InferCommands {
    /// Run inference on an image
    Run {
        /// Model ID or name (supports fuzzy matching by default)
        model_id: String,

        /// Image path, URL, or - for stdin
        #[arg(short, long)]
        image: String,

        /// Confidence threshold (0.0-1.0)
        #[arg(long)]
        conf_threshold: Option<f32>,

        /// IoU threshold for NMS (0.0-1.0)
        #[arg(long)]
        iou_threshold: Option<f32>,

        /// Maximum number of detections
        #[arg(long)]
        max_detections: Option<u32>,

        /// Text prompt for open-set detection (e.g., "cat . dog . person")
        /// Works with Grounding DINO, YOLOE-X26, etc.
        #[arg(short = 't', long)]
        text: Option<String>,

        /// Match mode: fuzzy (default), strict, exact
        #[arg(short = 'm', long, default_value = "fuzzy")]
        r#match: String,

        /// Output format: table, json
        #[arg(short, long, default_value = "table")]
        output: String,

        /// Model source backend: auto (match loaded model), vtserver (load version_id from VT Server)
        #[arg(short = 's', long, default_value = "auto")]
        source: String,
    },

    /// Stream frames from a local video to the inference server (bidi)
    Stream {
        /// Path to a local video file (mp4, avi, mov, mkv, ...)
        video: String,
        #[arg(short, long)]
        model: String,
        /// Confidence threshold (0.0-1.0)
        #[arg(long)]
        conf_threshold: Option<f32>,
        /// Number of frames to send (default: all)
        #[arg(short, long)]
        frames: Option<u32>,
    },

    /// Model management (list, load, unload, status, reload)
    Model {
        #[command(subcommand)]
        command: ModelCommands,
    },

    /// Check inference server health
    Health,

    /// Manage local model cache
    Cache {
        #[command(subcommand)]
        command: CacheCommands,
    },
}

#[derive(Subcommand)]
pub enum ModelCommands {
    /// List loaded models on inference server
    List,

    /// Load a model from local path or URL
    Load {
        /// Source: local path or URL
        source: String,

        /// Model ID (auto-generated if not specified)
        #[arg(short, long)]
        model_id: Option<String>,
    },

    /// Unload a model from inference server
    Unload { model_id: String },

    /// Get model status
    Status { model_id: String },

    /// Reload a model
    Reload { model_id: String },

    /// Load a model from a URL
    LoadFromUrl {
        /// URL of the model package to download (kept distinct from the
        /// global `-u/--url` inference-server override)
        model_url: String,
        #[arg(short, long)]
        model_id: Option<String>,
        #[arg(long)]
        checksum: Option<String>,
    },

    /// Load a model from VT Server by version_id
    LoadFromVTServer {
        version_id: String,
        #[arg(short, long)]
        model_id: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum CacheCommands {
    /// List cached models
    List,
    /// Clear all cached models
    Clear,
    /// Remove specific cached model
    Remove {
        model: String,
        /// Skip confirmation (required in non-interactive sessions)
        #[arg(short = 'y', long)]
        yes: bool,
    },
}

impl InferCommands {
    pub async fn run(&self, infer_url: Option<&str>) -> Result<()> {
        let settings = Settings::new()?;
        let server = match infer_url {
            Some(url) => url.to_string(),
            None => settings.get_inference_server()?,
        };
        let client = InferenceClient::new(&server, settings.get_inference_api_key().as_deref());

        match self {
            InferCommands::Run {
                model_id,
                image,
                conf_threshold,
                iou_threshold,
                max_detections,
                text,
                r#match,
                output,
                source,
            } => {
                let source = validate_source(source)?;
                if source == "vtserver" {
                    let req = crate::generated::LoadFromVTServerRequest {
                        version_id: model_id.clone(),
                        ..Default::default()
                    };
                    eprintln!("Loading model from VT Server (version {})...", model_id);
                    let resp = client.load_from_vt_server(&req).await?;
                    if !resp.success {
                        return Err(VtCliError::Api(format!(
                            "load from VT Server failed: {}",
                            resp.message.as_deref().unwrap_or("unknown error")
                        )));
                    }
                    self.run_infer(
                        &client,
                        &resp.model_id,
                        image,
                        *conf_threshold,
                        *iou_threshold,
                        *max_detections,
                        text.as_ref(),
                        r#match,
                        output,
                    )
                    .await
                } else {
                    self.run_infer(
                        &client,
                        model_id,
                        image,
                        *conf_threshold,
                        *iou_threshold,
                        *max_detections,
                        text.as_ref(),
                        r#match,
                        output,
                    )
                    .await
                }
            }
            InferCommands::Stream {
                video,
                model,
                conf_threshold,
                frames,
            } => {
                self.run_stream(&client, video, model, *conf_threshold, *frames)
                    .await
            }
            InferCommands::Model { command } => self.run_model_command(&client, command).await,
            InferCommands::Health => self.health_check(&client).await,
            InferCommands::Cache { command } => self.run_cache_command(&settings, command).await,
        }
    }

    // === Run inference ===

    // Flags map 1:1 to CLI options; grouping into a params struct is out of scope.
    #[allow(clippy::too_many_arguments)]
    async fn run_infer(
        &self,
        client: &InferenceClient,
        model_id: &str,
        image: &str,
        conf_threshold: Option<f32>,
        iou_threshold: Option<f32>,
        max_detections: Option<u32>,
        text: Option<&String>,
        r#match: &str,
        output: &str,
    ) -> Result<()> {
        let match_mode = match r#match {
            "strict" => MatchMode::Strict,
            "exact" => MatchMode::Exact,
            _ => MatchMode::Fuzzy,
        };

        let mut resolver = ModelResolver::new(client.clone());
        let resolved = resolver.resolve(model_id, match_mode).await?;
        eprintln!("Using model: {}", resolved.model_id.green());

        let image_data = load_image(image).await?;

        let config =
            if conf_threshold.is_some() || iou_threshold.is_some() || max_detections.is_some() {
                Some(InferConfig {
                    conf_threshold,
                    iou_threshold,
                    max_detections,
                    ..Default::default()
                })
            } else {
                None
            };

        let request = InferRequest {
            model_id: resolved.model_id,
            image_data,
            config: config.into(),
            text_prompt: text.cloned(),
            ..Default::default()
        };

        eprintln!("Running inference...");
        let response = client.infer(&request).await?;
        eprintln!(
            "{} Inference complete in {:.1}ms",
            "✓".green(),
            response.latency_ms
        );

        let detections: Vec<_> = response
            .results
            .into_option()
            .map(|r| r.detections)
            .unwrap_or_default();

        if output == "json" {
            println!("{}", serde_json::to_string_pretty(&detections)?);
        } else if detections.is_empty() {
            println!("No detections found.");
        } else {
            #[derive(tabled::Tabled)]
            struct DetRow {
                label: String,
                confidence: String,
                bbox: String,
            }
            let rows: Vec<_> = detections
                .iter()
                .map(|d| DetRow {
                    label: d.label.clone(),
                    confidence: format!("{:.0}%", d.confidence * 100.0),
                    bbox: format!(
                        "[{:.0},{:.0},{:.0},{:.0}]",
                        d.bbox[0], d.bbox[1], d.bbox[2], d.bbox[3]
                    ),
                })
                .collect();
            println!("{}", Table::new(rows));
        }

        Ok(())
    }

    // === Stream inference (bidi) ===

    async fn run_stream(
        &self,
        client: &InferenceClient,
        video: &str,
        model: &str,
        conf_threshold: Option<f32>,
        frames: Option<u32>,
    ) -> Result<()> {
        let stream_id = uuid::Uuid::new_v4().to_string();

        let mut bidi = client
            .bidi_client()?
            .infer_stream()
            .await
            .map_err(|e| VtCliError::Api(format!("infer_stream failed: {}", e)))?;

        // Decode the video to JPEG frames via ffmpeg. The server's decode_image()
        // accepts encoded bytes (image::load_from_memory auto-detects JPEG/PNG),
        // so emit mjpeg — NOT raw RGB24, which decode_image cannot detect.
        let mut child = tokio::process::Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-i",
                video,
                "-vcodec",
                "mjpeg",
                "-q:v",
                "2",
                "-f",
                "image2pipe",
                "-",
            ])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| {
                VtCliError::Api(format!("failed to spawn ffmpeg (is it installed?): {}", e))
            })?;
        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| VtCliError::Api("no ffmpeg stdout".to_string()))?;

        // Read ffmpeg output in chunks, split complete JPEG frames on
        // SOI (0xFFD8) .. EOI (0xFFD9) markers, and send each frame.
        use tokio::io::AsyncReadExt;
        let max_frames = frames.unwrap_or(u32::MAX);
        let mut buf: Vec<u8> = Vec::new();
        let mut read_buf = [0u8; 65536];
        let mut sent: u32 = 0;
        'feed: loop {
            let n = stdout
                .read(&mut read_buf)
                .await
                .map_err(|e| VtCliError::Api(format!("failed reading ffmpeg output: {}", e)))?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&read_buf[..n]);

            while let Some(frame) = take_next_jpeg(&mut buf) {
                let config = match conf_threshold {
                    Some(c) => buffa::MessageField::some(InferConfig {
                        conf_threshold: Some(c),
                        ..Default::default()
                    }),
                    None => buffa::MessageField::default(),
                };
                bidi.send(InferStreamRequest {
                    stream_id: stream_id.clone(),
                    model_id: model.to_string(),
                    frame_data: frame,
                    config,
                    ..Default::default()
                })
                .await
                .map_err(|e| VtCliError::Api(format!("failed sending frame: {}", e)))?;
                sent += 1;
                if sent >= max_frames {
                    break 'feed;
                }
            }
        }
        bidi.close_send();

        // Collect and print responses (one per sent frame).
        let mut idx: u64 = 0;
        while let Some(msg) = bidi
            .message::<InferStreamResponse>()
            .await
            .map_err(|e| VtCliError::Api(format!("infer_stream failed: {}", e)))?
        {
            let resp = msg.to_owned_message();
            let n = resp
                .result
                .as_option()
                .map(|r| r.detections.len())
                .unwrap_or(0);
            println!(
                "frame {}: {} detection(s), {:.1} ms",
                idx, n, resp.latency_ms
            );
            idx += 1;
        }
        Ok(())
    }

    // === Model management ===

    async fn run_model_command(
        &self,
        client: &InferenceClient,
        command: &ModelCommands,
    ) -> Result<()> {
        match command {
            ModelCommands::List => self.list_models(client).await,
            ModelCommands::Load { source, model_id } => {
                self.load_model(client, source, model_id).await
            }
            ModelCommands::Unload { model_id } => self.unload_model(client, model_id).await,
            ModelCommands::Status { model_id } => self.model_status(client, model_id).await,
            ModelCommands::Reload { model_id } => self.reload_model(client, model_id).await,
            ModelCommands::LoadFromUrl {
                model_url,
                model_id,
                checksum,
            } => {
                let req = LoadFromUrlRequest {
                    url: model_url.clone(),
                    model_id: model_id.clone(),
                    checksum: checksum.clone(),
                    ..Default::default()
                };
                let resp = client.load_model_from_url(&req).await?;
                if resp.success {
                    eprintln!("{} Model {} loaded", "✓".green(), resp.model_id);
                } else {
                    eprintln!("{} Failed: {}", "✗".red(), resp.message.unwrap_or_default());
                }
                Ok(())
            }
            ModelCommands::LoadFromVTServer {
                version_id,
                model_id,
            } => {
                let req = LoadFromVTServerRequest {
                    version_id: version_id.clone(),
                    model_id: model_id.clone(),
                    ..Default::default()
                };
                let resp = client.load_from_vt_server(&req).await?;
                if resp.success {
                    eprintln!("{} Model {} loaded", "✓".green(), resp.model_id);
                } else {
                    eprintln!("{} Failed: {}", "✗".red(), resp.message.unwrap_or_default());
                }
                Ok(())
            }
        }
    }

    async fn list_models(&self, client: &InferenceClient) -> Result<()> {
        eprintln!("Fetching models from inference server...");
        let response = client.list_models().await?;
        let format = crate::output::output_format();

        if response.models.is_empty() && format == crate::output::OutputFormat::Table {
            eprintln!("No models loaded.");
            return Ok(());
        }

        if !response.models.is_empty() {
            eprintln!("Found {} model(s):", response.models.len());
        }

        match format {
            // JSON keeps the full label array; the count is only a table column.
            crate::output::OutputFormat::Json => {
                #[derive(serde::Serialize)]
                struct ModelJsonRow {
                    id: String,
                    model_type: String,
                    status: String,
                    labels: Vec<String>,
                }
                let rows: Vec<ModelJsonRow> = response
                    .models
                    .iter()
                    .map(|m| ModelJsonRow {
                        id: m.id.clone(),
                        model_type: m.model_type.clone(),
                        status: m.status.clone(),
                        labels: m.labels.clone(),
                    })
                    .collect();
                println!("{}", serde_json::to_string_pretty(&rows)?);
            }
            crate::output::OutputFormat::Table => {
                #[derive(serde::Serialize, tabled::Tabled)]
                struct ModelRow {
                    id: String,
                    model_type: String,
                    status: String,
                    labels: usize,
                }
                let rows: Vec<ModelRow> = response
                    .models
                    .iter()
                    .map(|m| ModelRow {
                        id: m.id.clone(),
                        model_type: m.model_type.clone(),
                        status: m.status.clone(),
                        labels: m.labels.len(),
                    })
                    .collect();
                crate::output::print_list(&rows, format);
            }
        }

        Ok(())
    }

    async fn load_model(
        &self,
        client: &InferenceClient,
        source: &str,
        model_id: &Option<String>,
    ) -> Result<()> {
        let model_source = if source.starts_with("http://") || source.starts_with("https://") {
            ModelSource {
                source: Some(crate::generated::model_source::Source::Url(Box::new(
                    ModelUrl {
                        url: source.to_string(),
                        ..Default::default()
                    },
                ))),
                ..Default::default()
            }
        } else {
            ModelSource {
                source: Some(crate::generated::model_source::Source::LocalPath(
                    source.to_string(),
                )),
                ..Default::default()
            }
        };

        let request = LoadModelRequest {
            source: Some(model_source).into(),
            model_id: model_id.clone(),
            ..Default::default()
        };

        eprintln!("Loading model from {}...", source);
        let response = client.load_model(&request).await?;

        if response.success {
            eprintln!("{} Model {} loaded", "✓".green(), response.model_id);
        } else {
            eprintln!(
                "{} Failed: {}",
                "✗".red(),
                response.message.unwrap_or_default()
            );
        }

        Ok(())
    }

    async fn unload_model(&self, client: &InferenceClient, model_id: &str) -> Result<()> {
        eprintln!("Unloading model {}...", model_id);
        client.unload_model(model_id).await?;
        eprintln!("{} Model unloaded", "✓".green());
        Ok(())
    }

    async fn model_status(&self, client: &InferenceClient, model_id: &str) -> Result<()> {
        let status = client.get_model_status(model_id).await?;
        println!("Model: {}", status.id);
        println!("  Version:     {}", status.version);
        println!("  Type:        {}", status.model_type);
        println!("  Status:      {}", status.status);
        if let Some(loaded_at) = status.loaded_at {
            println!("  Loaded at:   {}", loaded_at);
        }
        println!("  Source:      {}", status.source);
        Ok(())
    }

    async fn reload_model(&self, client: &InferenceClient, model_id: &str) -> Result<()> {
        eprintln!("Reloading model {}...", model_id);
        let response = client.reload_model(model_id).await?;
        if response.success {
            eprintln!("{} Model {} reloaded", "✓".green(), response.model_id);
        } else {
            eprintln!(
                "{} Failed: {}",
                "✗".red(),
                response.message.unwrap_or_default()
            );
        }
        Ok(())
    }

    // === Health check ===

    async fn health_check(&self, client: &InferenceClient) -> Result<()> {
        eprintln!("Checking inference server health...");
        let response = client.health().await?;
        println!("{} Server status: {}", "✓".green(), response.status);
        Ok(())
    }

    // === Cache management ===

    async fn run_cache_command(&self, settings: &Settings, command: &CacheCommands) -> Result<()> {
        let cache = ModelCache::new(settings)?;

        match command {
            CacheCommands::List => {
                let models = cache.list()?;
                if models.is_empty() {
                    eprintln!("No cached models.");
                } else {
                    eprintln!("Cached models:");
                    for m in models {
                        let age = m.age_secs() / (24 * 60 * 60);
                        println!("  {} ({}) - {} days old", m.model_id, m.backend, age);
                    }
                }
            }
            CacheCommands::Clear => {
                cache.clear_all()?;
                eprintln!("{} Cache cleared", "✓".green());
            }
            CacheCommands::Remove { model, yes } => {
                crate::output::confirm_destructive(&format!("inference model '{model}'"), *yes)?;
                let models = cache.list()?;
                let cached = models.iter().find(|m| m.model_id == *model);
                if let Some(c) = cached {
                    cache.remove(c)?;
                    eprintln!("{} Removed {}", "✓".green(), model);
                } else {
                    eprintln!("Model {} not found in cache", model);
                }
            }
        }

        Ok(())
    }
}

/// Split one complete JPEG frame (SOI..EOI inclusive) off the front of `buf`.
/// Returns None until a full frame has arrived; drops bytes before the SOI.
/// Reliable because JPEG byte-stuffing keeps 0xFFD8/0xFFD9 out of entropy-coded data.
fn take_next_jpeg(buf: &mut Vec<u8>) -> Option<Vec<u8>> {
    let start = find_marker(buf, 0xD8)?; // first SOI
    let end = find_marker(&buf[start + 2..], 0xD9)? + start + 2; // first EOI after SOI
    let frame = buf.drain(..end + 2).collect::<Vec<_>>();
    Some(frame[start..].to_vec())
}

/// Index of the first `0xFF <marker>` byte pair in `data`, or None.
fn find_marker(data: &[u8], marker: u8) -> Option<usize> {
    data.windows(2).position(|w| w[0] == 0xFF && w[1] == marker)
}

/// Validate a `--source` backend value, returning the canonical name.
fn validate_source(source: &str) -> Result<String> {
    match source {
        "auto" | "vtserver" => Ok(source.to_string()),
        other => Err(crate::error::VtCliError::InvalidInput(format!(
            "unknown --source '{}'; use auto or vtserver",
            other
        ))),
    }
}

pub(crate) async fn load_image(source: &str) -> Result<Vec<u8>> {
    if source == "-" {
        Ok(tokio::task::spawn_blocking(|| {
            let mut buffer = Vec::new();
            io::stdin().read_to_end(&mut buffer)?;
            Ok::<_, io::Error>(buffer)
        })
        .await??)
    } else if source.starts_with("http://") || source.starts_with("https://") {
        Ok(reqwest::get(source).await?.bytes().await?.to_vec())
    } else {
        Ok(tokio::fs::read(Path::new(source)).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::{find_marker, take_next_jpeg, validate_source, ModelCommands};
    use crate::cli::{Cli, Commands, InferCommands};
    use clap::Parser;

    #[test]
    fn infer_load_from_url_keeps_model_url_out_of_global_url_option() {
        // Regression: the global `-u/--url` (inference-server override) shared
        // the arg id `url` with the load-from-url positional, so the model URL
        // landed in the option and the request went to the model URL instead
        // of the configured server.
        let cli = Cli::try_parse_from([
            "vt-cli",
            "infer",
            "-u",
            "http://server:23047",
            "model",
            "load-from-url",
            "http://model.example/x.onnx",
            "-m",
            "mid",
        ])
        .unwrap();
        let Commands::Infer { url, command } = cli.command else {
            panic!("expected infer command");
        };
        assert_eq!(url.as_deref(), Some("http://server:23047"));
        let InferCommands::Model { command } = command else {
            panic!("expected model subcommand");
        };
        let ModelCommands::LoadFromUrl {
            model_url,
            model_id,
            checksum,
        } = command
        else {
            panic!("expected load-from-url");
        };
        assert_eq!(model_url, "http://model.example/x.onnx");
        assert_eq!(model_id.as_deref(), Some("mid"));
        assert!(checksum.is_none());
    }

    #[test]
    fn source_validation_accepts_auto_and_vtserver() {
        assert!(validate_source("auto").is_ok());
        assert!(validate_source("vtserver").is_ok());
    }

    #[test]
    fn source_validation_rejects_unsupported_backends() {
        assert!(validate_source("local").is_err());
        assert!(validate_source("roboflow").is_err());
        assert!(validate_source("bogus").is_err());
    }

    #[test]
    fn take_next_jpeg_emits_full_eoi() {
        // Regression: the emitted frame must include the EOI's second byte
        // (0xD9), not stop at the leading 0xFF. Bytes before the SOI are dropped.
        let mut buf = vec![0x11u8, 0xFF, 0xD8, 0xAA, 0xFF, 0xD9, 0x22];
        let frame = take_next_jpeg(&mut buf).unwrap();
        assert_eq!(frame, vec![0xFF, 0xD8, 0xAA, 0xFF, 0xD9]);
        assert_eq!(buf, vec![0x22]);
    }

    #[test]
    fn take_next_jpeg_waits_for_complete_frame() {
        // SOI present but EOI not yet arrived -> None; once the 0xD9 arrives
        // the full frame is drained.
        let mut buf = vec![0xFFu8, 0xD8, 0xAA, 0xFF];
        assert!(take_next_jpeg(&mut buf).is_none());
        buf.extend_from_slice(&[0xD9, 0x00]);
        assert_eq!(
            take_next_jpeg(&mut buf).unwrap(),
            vec![0xFF, 0xD8, 0xAA, 0xFF, 0xD9]
        );
        assert_eq!(buf, vec![0x00]);
    }

    #[test]
    fn take_next_jpeg_handles_consecutive_frames() {
        let mut buf = vec![0xFFu8, 0xD8, 0x01, 0xFF, 0xD9, 0xFF, 0xD8, 0x02, 0xFF, 0xD9];
        assert_eq!(
            take_next_jpeg(&mut buf).unwrap(),
            vec![0xFF, 0xD8, 0x01, 0xFF, 0xD9]
        );
        assert_eq!(
            take_next_jpeg(&mut buf).unwrap(),
            vec![0xFF, 0xD8, 0x02, 0xFF, 0xD9]
        );
        assert!(take_next_jpeg(&mut buf).is_none());
    }

    #[test]
    fn find_marker_locates_ff_marker_pair() {
        assert_eq!(find_marker(&[0x00, 0xFF, 0xD9, 0x11], 0xD9), Some(1));
        assert_eq!(find_marker(&[0x00, 0xFF, 0xD8, 0x11], 0xD9), None);
        assert_eq!(find_marker(&[0xFF], 0xD8), None);
    }
}
