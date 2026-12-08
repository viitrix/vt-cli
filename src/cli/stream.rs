use clap::Subcommand;
use colored::Colorize;
use tabled::Table;

use crate::api::InferenceClient;
use crate::config::Settings;
use crate::error::{Result, VtCliError};
use crate::generated::{
    stream_source_config, CreateStreamRequest, StreamRtsp, StreamSourceConfig, StreamUrl,
    StreamWebcam,
};

#[derive(Subcommand)]
pub enum StreamCommands {
    /// Create a stream from video source
    Create {
        /// Source path or URL (local file, RTSP URL, or HTTP URL)
        source: String,

        /// Model ID for inference
        #[arg(short, long)]
        model: String,

        /// Source type: file, rtsp, url, webcam
        #[arg(short = 't', long, default_value = "file")]
        source_type: String,

        /// Target FPS (default: server config)
        #[arg(short, long)]
        fps: Option<u32>,

        /// Webcam device ID (only for source_type=webcam)
        #[arg(long)]
        device: Option<u32>,
    },

    /// List all streams
    List,

    /// Get stream details
    Get { stream_id: String },

    /// Start a stream
    Start { stream_id: String },

    /// Stop a stream
    Stop { stream_id: String },

    /// Delete a stream
    Delete {
        stream_id: String,
        /// Skip confirmation (required in non-interactive sessions)
        #[arg(short = 'y', long)]
        yes: bool,
    },

    /// Get inference results for a stream
    Results {
        stream_id: String,

        /// Maximum number of results to return (most recent)
        #[arg(short, long)]
        limit: Option<u32>,

        /// Output format: table, json
        #[arg(short, long, default_value = "table")]
        output: String,

        /// Watch for real-time results via SSE
        #[arg(short, long)]
        watch: bool,
    },

    /// Subscribe to a stream's results via connect-rpc (bidi)
    Subscribe {
        /// Stream ID to subscribe to
        stream_id: String,
    },
}

impl StreamCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let server = settings.get_inference_server()?;
        let client = InferenceClient::new(&server, settings.get_inference_api_key().as_deref());

        match self {
            StreamCommands::Create {
                source,
                model,
                source_type,
                fps,
                device,
            } => {
                let source_config = build_source_config(source, source_type, *device)?;

                let request = CreateStreamRequest {
                    source: Some(source_config).into(),
                    model_id: model.clone(),
                    fps: *fps,
                    ..Default::default()
                };

                eprintln!("Creating stream...");
                let response = client.create_stream(&request).await?;
                println!("{}", response.stream_id);
                eprintln!(
                    "{} Stream created (status: {})",
                    "✓".green(),
                    response.status
                );
            }

            StreamCommands::List => {
                let response = client.list_streams().await?;
                #[derive(serde::Serialize, tabled::Tabled)]
                struct StreamRow {
                    id: String,
                    status: String,
                    model: String,
                    fps: String,
                }
                let rows: Vec<StreamRow> = response
                    .streams
                    .iter()
                    .map(|s| StreamRow {
                        id: s.stream_id.clone(),
                        status: s.status.clone(),
                        model: s.model_id.clone().unwrap_or("-".into()),
                        fps: s.fps.map(|f| f.to_string()).unwrap_or("-".into()),
                    })
                    .collect();
                if rows.is_empty()
                    && crate::output::output_format() == crate::output::OutputFormat::Table
                {
                    eprintln!("No streams.");
                    return Ok(());
                }
                if !rows.is_empty() {
                    eprintln!("Found {} stream(s):", rows.len());
                }
                crate::output::print_list(&rows, crate::output::output_format());
            }

            StreamCommands::Get { stream_id } => {
                let s = client.get_stream(stream_id).await?;
                println!("Stream:       {}", s.stream_id);
                println!("Status:       {}", s.status);
                if let Some(model) = &s.model_id {
                    println!("Model:        {}", model);
                }
                if let Some(fps) = s.fps {
                    println!("FPS:          {}", fps);
                }
            }

            StreamCommands::Start { stream_id } => {
                client.start_stream(stream_id).await?;
                eprintln!("{} Stream {} started", "✓".green(), stream_id);
            }

            StreamCommands::Stop { stream_id } => {
                client.stop_stream(stream_id).await?;
                eprintln!("{} Stream {} stopped", "✓".green(), stream_id);
            }

            StreamCommands::Delete { stream_id, yes } => {
                crate::output::confirm_destructive(&format!("stream '{stream_id}'"), *yes)?;
                client.delete_stream(stream_id).await?;
                eprintln!("{} Stream {} deleted", "✓".green(), stream_id);
            }

            StreamCommands::Results {
                stream_id,
                limit,
                output,
                watch,
            } => {
                if *watch {
                    return Self::watch_results(&settings, stream_id, output).await;
                }

                let resp = client.get_stream_results(stream_id, *limit).await?;

                if resp.results.is_empty() {
                    eprintln!("No results for stream {}.", stream_id);
                    return Ok(());
                }

                eprintln!(
                    "Stream {} — {} results (total: {}):",
                    stream_id,
                    resp.results.len(),
                    resp.total
                );

                if output == "json" {
                    let json: Vec<_> = resp.results.iter().map(|r| serde_json::json!({
                        "frame_number": r.frame_number,
                        "timestamp": r.timestamp,
                        "detections": r.result.as_option().map(|ir| ir.detections.iter().map(|d| serde_json::json!({
                            "label": d.label,
                            "confidence": d.confidence,
                            "bbox": d.bbox,
                            "track_id": d.track_id,
                        })).collect::<Vec<_>>()).unwrap_or_default(),
                    })).collect();
                    println!("{}", serde_json::to_string_pretty(&json)?);
                } else {
                    #[derive(tabled::Tabled)]
                    struct ResultRow {
                        frame: String,
                        detections: String,
                        time: String,
                    }
                    let rows: Vec<_> = resp
                        .results
                        .iter()
                        .map(|r| {
                            let det_count = r
                                .result
                                .as_option()
                                .map(|ir| ir.detections.len())
                                .unwrap_or(0);
                            ResultRow {
                                frame: r.frame_number.to_string(),
                                detections: det_count.to_string(),
                                time: chrono::DateTime::from_timestamp_millis(r.timestamp)
                                    .map(|t| t.format("%H:%M:%S%.3f").to_string())
                                    .unwrap_or_else(|| r.timestamp.to_string()),
                            }
                        })
                        .collect();
                    println!("{}", Table::new(rows));
                }
            }

            StreamCommands::Subscribe { stream_id } => {
                self.run_subscribe(&client, stream_id).await?
            }
        }

        Ok(())
    }

    async fn run_subscribe(&self, client: &InferenceClient, stream_id: &str) -> Result<()> {
        use crate::generated::{subscribe_request, StreamResult, Subscribe, SubscribeRequest};

        let mut bidi = client
            .stream_client()?
            .subscribe_stream()
            .await
            .map_err(|e| VtCliError::Api(format!("failed to open SubscribeStream: {}", e)))?;

        // The server relays dispatched results for this stream_id until it sees an
        // Unsubscribe (or the request stream closes on Ctrl-C).
        bidi.send(SubscribeRequest {
            action: Some(subscribe_request::Action::Subscribe(Box::new(Subscribe {
                stream_id: stream_id.to_string(),
                ..Default::default()
            }))),
            ..Default::default()
        })
        .await
        .map_err(|e| VtCliError::Api(format!("failed to subscribe: {}", e)))?;

        eprintln!(
            "{} Subscribed to {} (Ctrl-C to stop)",
            "◎".cyan(),
            stream_id
        );
        while let Some(msg) = bidi
            .message::<StreamResult>()
            .await
            .map_err(|e| VtCliError::Api(format!("SubscribeStream failed: {}", e)))?
        {
            let r = msg.to_owned_message();
            let n = r
                .result
                .as_option()
                .map(|ir| ir.detections.len())
                .unwrap_or(0);
            let time = chrono::DateTime::from_timestamp_millis(r.timestamp)
                .map(|t| t.format("%H:%M:%S%.3f").to_string())
                .unwrap_or_else(|| r.timestamp.to_string());
            println!("{} status={} detections={}", time, r.status, n);
        }
        Ok(())
    }

    async fn watch_results(
        settings: &Settings,
        stream_id: &str,
        output: &str,
    ) -> crate::error::Result<()> {
        let server = settings.get_inference_server()?;
        let url = format!(
            "{}/streams/{}/results/stream",
            server.trim_end_matches('/'),
            stream_id
        );

        eprintln!(
            "{} Watching stream {} (press Ctrl-C to stop)",
            "◎".cyan(),
            stream_id
        );

        let client = reqwest::Client::new();
        let response = client
            .get(&url)
            .header("Accept", "text/event-stream")
            .send()
            .await?;

        if !response.status().is_success() {
            return Err(crate::error::VtCliError::Api(format!(
                "SSE connection failed: HTTP {}",
                response.status()
            )));
        }

        use futures::StreamExt;
        let mut stream = response.bytes_stream();
        let mut buffer = String::new();
        let mut frame_count: u64 = 0;

        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| crate::error::VtCliError::Api(e.to_string()))?;
            buffer.push_str(&String::from_utf8_lossy(&chunk));

            while let Some(pos) = buffer.find("\n\n") {
                let event_block = buffer[..pos].to_string();
                buffer = buffer[pos + 2..].to_string();
                if let Some(event) = parse_sse_event(&event_block) {
                    match event.event.as_deref() {
                        Some("result") => {
                            frame_count += 1;
                            if output == "json" {
                                println!("{}", event.data.unwrap_or_default());
                            } else {
                                print_result_frame(frame_count, &event.data.unwrap_or_default());
                            }
                        }
                        Some("done") => {
                            eprintln!("{} Stream ended ({} frames)", "✓".green(), frame_count);
                            return Ok(());
                        }
                        Some("warning") => {
                            eprintln!("{} {}", "⚠".yellow(), event.data.unwrap_or_default());
                        }
                        _ => {}
                    }
                }
            }
        }

        eprintln!(
            "{} SSE connection closed ({} frames)",
            "✓".green(),
            frame_count
        );
        Ok(())
    }
}

struct SseEvent {
    event: Option<String>,
    data: Option<String>,
}

fn parse_sse_event(block: &str) -> Option<SseEvent> {
    let mut event = None;
    let mut data = None;
    for line in block.lines() {
        if let Some(val) = line.strip_prefix("event: ") {
            event = Some(val.to_string());
        } else if let Some(val) = line.strip_prefix("data: ") {
            data = Some(val.to_string());
        }
    }
    if event.is_some() || data.is_some() {
        Some(SseEvent { event, data })
    } else {
        None
    }
}

fn print_result_frame(frame_num: u64, json_str: &str) {
    let parsed: serde_json::Value = match serde_json::from_str(json_str) {
        Ok(v) => v,
        Err(_) => {
            println!("{}", json_str);
            return;
        }
    };

    let frame = parsed["frame_number"].as_u64().unwrap_or(frame_num);
    let det_count = parsed["detections"]
        .as_array()
        .map(|a| a.len())
        .unwrap_or(0);
    let timestamp = parsed["timestamp"].as_i64().unwrap_or(0);
    let time_str = chrono::DateTime::from_timestamp_millis(timestamp)
        .map(|t| t.format("%H:%M:%S%.3f").to_string())
        .unwrap_or_else(|| timestamp.to_string());

    if det_count > 0 {
        let labels: Vec<String> = parsed["detections"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|d| {
                        let label = d["label"].as_str()?;
                        if let Some(tid) = d["track_id"].as_u64() {
                            Some(format!("{}_{}", label, tid))
                        } else {
                            Some(label.to_string())
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        println!(
            "{} frame={:<4} detections={:<3} {} [{}]",
            time_str,
            frame,
            det_count,
            "●".green(),
            labels.join(", ")
        );
    } else {
        println!("{} frame={:<4} detections=0", time_str, frame);
    }
}

fn build_source_config(
    source: &str,
    source_type: &str,
    device: Option<u32>,
) -> Result<StreamSourceConfig> {
    let source_variant = match source_type {
        "file" => stream_source_config::Source::VideoPath(source.to_string()),
        "rtsp" => stream_source_config::Source::Rtsp(Box::new(StreamRtsp {
            url: source.to_string(),
            username: None,
            password: None,
            ..Default::default()
        })),
        "url" => stream_source_config::Source::Url(Box::new(StreamUrl {
            url: source.to_string(),
            ..Default::default()
        })),
        "webcam" => stream_source_config::Source::Webcam(Box::new(StreamWebcam {
            device_id: device.unwrap_or(0),
            ..Default::default()
        })),
        other => {
            return Err(crate::error::VtCliError::InvalidInput(format!(
                "Unknown source type '{}'. Use: file, rtsp, url, webcam",
                other
            )))
        }
    };

    Ok(StreamSourceConfig {
        source: Some(source_variant),
        ..Default::default()
    })
}
