use crate::api::InferenceClient;
use crate::error::{Result, VtCliError};
use crate::generated::{
    ask_video_request, memory_query_request, summarize_video_request, AskVideoRequest,
    MemoryQueryRequest, SummarizeVideoRequest,
};
use clap::Subcommand;
use colored::Colorize;

#[derive(Subcommand)]
pub enum VideoCommands {
    Ask {
        source: String,
        prompt: String,
        #[arg(long, default_value = "file")]
        source_type: String,
        #[arg(long)]
        system_prompt: Option<String>,
        #[arg(long)]
        backend: Option<String>,
        #[arg(long)]
        max_tokens: Option<u32>,
        #[arg(long)]
        sample_fps: Option<u32>,
        #[arg(long)]
        max_frames: Option<u32>,
        #[arg(long)]
        stream: bool,
    },
    Summarize {
        source: String,
        #[arg(long, default_value = "file")]
        source_type: String,
        #[arg(long)]
        context: Option<String>,
        #[arg(long)]
        backend: Option<String>,
    },
    Memory {
        stream_id: String,
        #[arg(long)]
        start_ms: Option<i64>,
        #[arg(long)]
        event_type: Option<String>,
        #[arg(long)]
        track_id: Option<u64>,
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Extract still frames locally via ffmpeg (ADR-0004; no server call)
    ExtractFrames {
        /// Video file path or rtsp:// URL
        #[arg(long)]
        source: String,
        /// Frames per second (exactly one of --fps | --interval)
        #[arg(long)]
        fps: Option<f64>,
        /// Seconds between frames (exactly one of --fps | --interval)
        #[arg(long)]
        interval: Option<f64>,
        /// Only extract seconds START-END, e.g. 10-60
        #[arg(long)]
        range: Option<String>,
        /// Stop after this many frames (required for live streams: it is what
        /// bounds an uncapped source)
        #[arg(long)]
        max_frames: Option<u32>,
        /// Hard wall-clock cap in seconds; 0 means no timeout, matching the
        /// `--wait`/`--watch` convention elsewhere in this CLI
        #[arg(long, default_value_t = 600)]
        timeout_secs: u64,
        /// Directory to write frame_*.jpg into (created if missing)
        #[arg(long)]
        into_dir: String,
        /// Output format: table or json
        #[arg(short, long, default_value = "table")]
        output: String,
    },
}

/// Canonical source-kind tag after validating `source_type` against the allowed
/// values. Converted per-request into the generated oneof enum for AskVideo or
/// SummarizeVideo — the two messages declare structurally-identical but
/// DISTINCT oneof enum types (`ask_video_request::Source` vs
/// `summarize_video_request::Source`), so a single helper cannot return both;
/// the From impls below map the shared tag onto each.
enum VideoSource {
    File(String),
    Url(String),
    Stream(String),
}

fn source_config(source: &str, source_type: &str) -> Result<VideoSource> {
    Ok(match source_type {
        "file" => VideoSource::File(source.to_string()),
        "url" => VideoSource::Url(source.to_string()),
        "stream" => VideoSource::Stream(source.to_string()),
        other => {
            return Err(crate::error::VtCliError::InvalidInput(format!(
                "unknown source-type '{}' (file|url|stream)",
                other
            )))
        }
    })
}

impl From<VideoSource> for ask_video_request::Source {
    fn from(s: VideoSource) -> Self {
        match s {
            VideoSource::File(v) => Self::VideoPath(v),
            VideoSource::Url(v) => Self::VideoUrl(v),
            VideoSource::Stream(v) => Self::StreamId(v),
        }
    }
}

impl From<VideoSource> for summarize_video_request::Source {
    fn from(s: VideoSource) -> Self {
        match s {
            VideoSource::File(v) => Self::VideoPath(v),
            VideoSource::Url(v) => Self::VideoUrl(v),
            VideoSource::Stream(v) => Self::StreamId(v),
        }
    }
}

impl VideoCommands {
    pub async fn run(&self, client: &InferenceClient) -> Result<()> {
        match self {
            VideoCommands::Ask {
                source,
                prompt,
                source_type,
                system_prompt,
                backend,
                max_tokens,
                sample_fps,
                max_frames,
                stream,
            } => {
                let req = AskVideoRequest {
                    source: Some(source_config(source, source_type)?.into()),
                    prompt: prompt.clone(),
                    system_prompt: system_prompt.clone(),
                    backend: backend.clone(),
                    max_tokens: *max_tokens,
                    sample_fps: *sample_fps,
                    max_frames: *max_frames,
                    ..Default::default()
                };
                if *stream {
                    eprintln!("{} Streaming answer...", "◎".cyan());
                    client
                        .ask_video_stream(&req, |delta| {
                            print!("{}", delta);
                            Ok(())
                        })
                        .await?;
                    println!();
                } else {
                    let resp = client.ask_video(&req).await?;
                    println!("{}", resp.text);
                    eprintln!(
                        "{} tokens={} frames={} latency={:.0}ms model={}",
                        "✓".green(),
                        resp.input_tokens + resp.output_tokens,
                        resp.frames_sampled,
                        resp.latency_ms,
                        resp.model
                    );
                }
            }
            VideoCommands::Summarize {
                source,
                source_type,
                context,
                backend,
            } => {
                let req = SummarizeVideoRequest {
                    source: Some(source_config(source, source_type)?.into()),
                    context: context.clone(),
                    backend: backend.clone(),
                    ..Default::default()
                };
                let resp = client.summarize_video(&req).await?;
                println!("{}", resp.summary);
                eprintln!(
                    "{} tracks={} events={} model={}",
                    "✓".green(),
                    resp.track_count,
                    resp.event_count,
                    resp.model
                );
            }
            VideoCommands::Memory {
                stream_id,
                start_ms,
                event_type,
                track_id,
                limit,
            } => {
                if [start_ms.is_some(), event_type.is_some(), track_id.is_some()]
                    .iter()
                    .filter(|b| **b)
                    .count()
                    != 1
                {
                    return Err(crate::error::VtCliError::InvalidInput(
                        "provide exactly one of --start-ms | --event-type | --track-id".into(),
                    ));
                }
                let query = if let Some(v) = start_ms {
                    Some(memory_query_request::Query::StartMs(*v))
                } else if let Some(v) = event_type {
                    Some(memory_query_request::Query::EventType(v.clone()))
                } else {
                    Some(memory_query_request::Query::TrackId(track_id.unwrap()))
                };
                let req = MemoryQueryRequest {
                    stream_id: stream_id.clone(),
                    query,
                    limit: limit.unwrap_or(0),
                    ..Default::default()
                };
                let resp = client.query_memory(&req).await?;
                #[derive(serde::Serialize, tabled::Tabled)]
                struct MemoryRow {
                    timestamp: i64,
                    event_type: String,
                    description: String,
                }
                let rows: Vec<MemoryRow> = resp
                    .entries
                    .iter()
                    .map(|e| MemoryRow {
                        timestamp: e.timestamp,
                        event_type: e.event_type.clone(),
                        description: e.description.clone(),
                    })
                    .collect();
                if rows.is_empty()
                    && crate::output::output_format() == crate::output::OutputFormat::Table
                {
                    eprintln!("No memory entries found.");
                    return Ok(());
                }
                crate::output::print_list(&rows, crate::output::output_format());
            }
            VideoCommands::ExtractFrames {
                source,
                fps,
                interval,
                range,
                max_frames,
                timeout_secs,
                into_dir,
                output,
            } => {
                // Local media operation (ADR-0004): runs ffmpeg inside the
                // harness/container; the inference client stays unused.
                let _ = client;
                std::fs::create_dir_all(into_dir)?;
                let pattern = format!("{}/frame_%08d.jpg", into_dir.trim_end_matches('/'));
                let args = ffmpeg_extract_args(
                    source,
                    *fps,
                    *interval,
                    range.as_deref(),
                    *max_frames,
                    &pattern,
                )?;
                eprintln!("{} ffmpeg {}", "◎".cyan(), shell_join(&args));
                run_ffmpeg_with_timeout(&args, *timeout_secs)?;
                let frames = count_frames(into_dir)?;
                let summary = ExtractFramesSummary { source, into_dir, frames };
                crate::output::print_list(
                    std::slice::from_ref(&summary),
                    crate::output::OutputFormat::from_str(output),
                );
            }
        }
        Ok(())
    }
}

/// Validate sampling options and assemble the ffmpeg argument list for
/// extract-frames. Pure so the CLI arg rules stay unit-testable.
fn ffmpeg_extract_args(
    source: &str,
    fps: Option<f64>,
    interval: Option<f64>,
    range: Option<&str>,
    max_frames: Option<u32>,
    pattern: &str,
) -> Result<Vec<String>> {
    let rate = match (fps, interval) {
        (Some(f), None) => {
            if f <= 0.0 {
                return Err(crate::error::VtCliError::InvalidInput(
                    "--fps must be > 0".to_string(),
                ));
            }
            format!("fps={f}")
        }
        (None, Some(s)) => {
            if s <= 0.0 {
                return Err(crate::error::VtCliError::InvalidInput(
                    "--interval must be > 0".to_string(),
                ));
            }
            format!("fps=1/{s}")
        }
        _ => {
            return Err(crate::error::VtCliError::InvalidInput(
                "provide exactly one of --fps | --interval".to_string(),
            ))
        }
    };

    // A frame cap is what makes an RTSP probe bounded: a live stream has no
    // duration, so `--range` alone cannot stop it. It is emitted as an output
    // option (`-frames:v`) rather than a `trim` filter: a trim in the filter
    // chain would also need a paired setpts to stay timestamp-correct, while
    // `-frames:v` stops the output after N frames with no such caveat.
    let frame_limit = match max_frames {
        Some(0) => {
            return Err(crate::error::VtCliError::InvalidInput(
                "--max-frames must be > 0".to_string(),
            ))
        }
        Some(limit) => Some(limit.to_string()),
        None => None,
    };

    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];
    if let Some(r) = range {
        let (start, end) = r.split_once('-').ok_or_else(|| {
            crate::error::VtCliError::InvalidInput(format!("--range expects START-END seconds, got '{}'", r))
        })?;
        let start: f64 = start.trim().parse().map_err(|_| {
            crate::error::VtCliError::InvalidInput(format!("--range START is not a number: '{}'", start))
        })?;
        let end: f64 = end.trim().parse().map_err(|_| {
            crate::error::VtCliError::InvalidInput(format!("--range END is not a number: '{}'", end))
        })?;
        if end <= start {
            return Err(crate::error::VtCliError::InvalidInput("--range END must be > START".into()));
        }
        // -ss as input option resets timestamps, so duration (-t), not -to.
        args.push("-ss".into());
        args.push(format!("{}", start));
        args.push("-t".into());
        args.push(format!("{}", end - start));
    }
    args.push("-i".into());
    args.push(source.to_string());
    args.push("-vf".into());
    args.push(rate);
    if let Some(limit) = frame_limit {
        args.push("-frames:v".to_string());
        args.push(limit);
    }
    args.push(pattern.to_string());
    Ok(args)
}

/// The instant at which an ffmpeg run must be killed, or `None` for no cap.
///
/// `0` means *no timeout* -- the repo-wide `--timeout-secs` convention (see
/// `jobs::wait_for_terminal`). A bounded run on a live source is bounded by
/// `--max-frames`, not by the clock.
///
/// A non-zero value is added with a checked add: `Instant::now() + huge`
/// panics on overflow, which would turn a CLI flag into a crash instead of the
/// structured non-zero exit the flag contract promises.
fn deadline_from(
    now: std::time::Instant,
    timeout_secs: u64,
) -> Result<Option<std::time::Instant>> {
    if timeout_secs == 0 {
        return Ok(None);
    }
    now.checked_add(std::time::Duration::from_secs(timeout_secs))
        .map(Some)
        .ok_or_else(|| {
            VtCliError::InvalidInput(format!("--timeout-secs {timeout_secs} is too large"))
        })
}

/// Run ffmpeg with a hard wall-clock cap (0 seconds = no cap).
///
/// ffmpeg blocks indefinitely on an unreachable RTSP URL; without this the
/// agent's turn would hang rather than fail.
fn run_ffmpeg_with_timeout(args: &[String], timeout_secs: u64) -> Result<()> {
    // ORDERING IS LOAD-BEARING: resolve the deadline *before* spawning. An
    // unusable `--timeout-secs` (so large the deadline overflows `Instant`)
    // must return while no process exists yet -- a `?` after `spawn()` would
    // leave ffmpeg running, because dropping a `std::process::Child` does not
    // kill it, and an orphaned child here runs *uncapped*. Do not move the
    // spawn above this line.
    let deadline = deadline_from(std::time::Instant::now(), timeout_secs)?;

    let mut child = std::process::Command::new("ffmpeg")
        .args(args)
        .stdout(std::process::Stdio::null())
        .spawn()?;

    loop {
        let status = match child.try_wait() {
            Ok(status) => status,
            Err(err) => {
                // Never leave ffmpeg running: an orphaned child would keep
                // writing frames from an uncapped stream.
                let _ = child.kill();
                let _ = child.wait();
                return Err(err.into());
            }
        };
        if let Some(status) = status {
            if !status.success() {
                return Err(VtCliError::InvalidInput(format!("ffmpeg exited with {status}")));
            }
            return Ok(());
        }
        if let Some(deadline) = deadline {
            if std::time::Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(VtCliError::InvalidInput(format!(
                    "ffmpeg exceeded {timeout_secs}s -- is the source reachable?"
                )));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

fn shell_join(args: &[String]) -> String {
    args.iter().map(|a| a.as_str()).collect::<Vec<_>>().join(" ")
}

fn count_frames(dir: &str) -> Result<usize> {
    Ok(std::fs::read_dir(dir)?
        .filter_map(std::result::Result::ok)
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("frame_") && name.ends_with(".jpg")
        })
        .count())
}

#[derive(serde::Serialize, tabled::Tabled)]
struct ExtractFramesSummary<'a> {
    source: &'a str,
    into_dir: &'a str,
    frames: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_exactly_one_rate_option() {
        let err = ffmpeg_extract_args("v.mp4", None, None, None, None, "/tmp/f_%08d.jpg").unwrap_err();
        assert!(err.to_string().contains("--fps | --interval"));
        let err = ffmpeg_extract_args("v.mp4", Some(2.0), Some(1.0), None, None, "/tmp/f_%08d.jpg").unwrap_err();
        assert!(err.to_string().contains("--fps | --interval"));
    }

    #[test]
    fn fps_mode_builds_filter() {
        let args = ffmpeg_extract_args("v.mp4", Some(2.0), None, None, None, "/tmp/f_%08d.jpg").unwrap();
        assert!(!args.windows(2).any(|w| w[0] == "-ss"));
        let vf = args.iter().position(|a| a == "-vf").unwrap();
        assert_eq!(args[vf + 1], "fps=2");
    }

    #[test]
    fn interval_mode_converts_to_fractional_fps() {
        let args = ffmpeg_extract_args("rtsp://x", None, Some(5.0), None, None, "/tmp/f_%08d.jpg").unwrap();
        let vf = args.iter().position(|a| a == "-vf").unwrap();
        assert_eq!(args[vf + 1], "fps=1/5");
    }

    #[test]
    fn range_uses_seek_plus_duration() {
        let args = ffmpeg_extract_args("v.mp4", Some(1.0), None, Some("10-60"), None, "/tmp/f_%08d.jpg").unwrap();
        let ss = args.iter().position(|a| a == "-ss").unwrap();
        assert_eq!(args[ss + 1], "10");
        let t = args.iter().position(|a| a == "-t").unwrap();
        assert_eq!(args[t + 1], "50");
    }

    #[test]
    fn range_rejects_bad_shapes() {
        assert!(ffmpeg_extract_args("v", Some(1.0), None, Some("10"), None, "/t_%08d.jpg").is_err());
        assert!(ffmpeg_extract_args("v", Some(1.0), None, Some("60-10"), None, "/t_%08d.jpg").is_err());
        assert!(ffmpeg_extract_args("v", Some(-1.0), None, None, None, "/t_%08d.jpg").is_err());
    }

    #[test]
    fn max_frames_becomes_an_output_option_before_the_pattern() {
        let args = ffmpeg_extract_args(
            "rtsp://cam/1",
            Some(1.0),
            None,
            None,
            Some(30),
            "/tmp/frame_%08d.jpg",
        )
        .unwrap();
        let frames_at = args
            .iter()
            .position(|a| a == "-frames:v")
            .expect("-frames:v present");
        assert_eq!(args[frames_at + 1], "30");
        // The limit is an OUTPUT option: it must sit before the pattern and
        // must not be folded into the -vf filter chain.
        assert_eq!(args.last().unwrap(), "/tmp/frame_%08d.jpg");
        assert!(frames_at < args.len() - 1);
        let vf = args.iter().position(|a| a == "-vf").expect("-vf present");
        assert_eq!(args[vf + 1], "fps=1");
    }

    #[test]
    fn max_frames_composes_with_interval_and_range() {
        let args = ffmpeg_extract_args(
            "clip.mp4",
            None,
            Some(2.0),
            Some("10-60"),
            Some(5),
            "/tmp/frame_%08d.jpg",
        )
        .unwrap();
        let vf = args.iter().position(|a| a == "-vf").expect("-vf present");
        assert_eq!(args[vf + 1], "fps=1/2");
        assert!(args.contains(&"-ss".to_string()));
        assert_eq!(args[args.iter().position(|a| a == "-frames:v").unwrap() + 1], "5");
    }

    #[test]
    fn max_frames_rejects_zero() {
        let err = ffmpeg_extract_args(
            "clip.mp4",
            Some(1.0),
            None,
            None,
            Some(0),
            "/tmp/frame_%08d.jpg",
        )
        .unwrap_err();
        assert!(err.to_string().contains("--max-frames"));
    }

    #[test]
    fn no_max_frames_emits_no_frame_limit() {
        let args = ffmpeg_extract_args(
            "clip.mp4",
            Some(1.0),
            None,
            None,
            None,
            "/tmp/frame_%08d.jpg",
        )
        .unwrap();
        assert!(!args.contains(&"-frames:v".to_string()));
        let vf = args.iter().position(|a| a == "-vf").expect("-vf present");
        assert_eq!(args[vf + 1], "fps=1");
    }

    #[test]
    fn zero_timeout_means_no_deadline() {
        // Matches the --wait/--watch convention in jobs.rs: 0 = forever.
        assert!(deadline_from(std::time::Instant::now(), 0)
            .unwrap()
            .is_none());
    }

    #[test]
    fn positive_timeout_yields_that_deadline() {
        let now = std::time::Instant::now();
        assert_eq!(
            deadline_from(now, 600).unwrap(),
            Some(now + std::time::Duration::from_secs(600))
        );
    }

    #[test]
    fn overflowing_timeout_is_invalid_input_not_a_panic() {
        // `Instant::now() + u64::MAX seconds` would panic; a CLI flag must
        // instead produce the structured non-zero exit.
        let err = deadline_from(std::time::Instant::now(), u64::MAX).unwrap_err();
        assert!(matches!(err, VtCliError::InvalidInput(_)), "got {err:?}");
        assert!(err.to_string().contains("--timeout-secs"));
    }

    #[test]
    fn invalid_timeout_is_rejected_before_ffmpeg_is_spawned() {
        // Regression guard for the orphaned-ffmpeg bug. The arg below carries
        // an interior NUL, so `spawn()` itself fails; whichever check runs
        // *first* is the one that names the error. Fixed order -> the timeout
        // is rejected and no child ever exists. Reordered (spawn first) -> the
        // error is an IO error from the failed spawn, and in the
        // overflowing-but-spawnable case the child would be left running:
        // a `std::process::Child` is not killed by dropping it, so ffmpeg
        // would outlive the CLI *uncapped*, which is the whole point of the
        // timeout.
        let args = vec!["\0".to_string()];
        let err = run_ffmpeg_with_timeout(&args, u64::MAX).unwrap_err();
        assert!(
            err.to_string().contains("--timeout-secs"),
            "deadline_from must run before spawn(); got {err:?}"
        );
    }
}
