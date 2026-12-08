mod progress;
mod response;
mod table;

pub use progress::*;
pub use response::*;
pub use table::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OutputFormat {
    #[default]
    Table,
    Json,
}

impl OutputFormat {
    // Inherent API pinned by cli/docs/superpowers/plans/2026-09-05-cli-batch2-p1.md; FromStr's
    // Result signature would change behavior for unknown input (currently defaults to Table).
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "json" => OutputFormat::Json,
            _ => OutputFormat::Table,
        }
    }
}

pub fn resolve_output(flag: Option<&str>, config: &str) -> OutputFormat {
    match flag {
        Some(s) => OutputFormat::from_str(s),
        None => OutputFormat::from_str(config),
    }
}

static OUTPUT_FORMAT: std::sync::OnceLock<OutputFormat> = std::sync::OnceLock::new();

/// Resolve once at startup: CLI flag wins over the config file (which
/// already includes the VT_OUTPUT_FORMAT env var via the config crate).
pub fn init_output(flag: Option<&str>) {
    let config_format = crate::config::Settings::new()
        .map(|s| s.output.format)
        .unwrap_or_else(|_| "table".to_string());
    let _ = OUTPUT_FORMAT.set(resolve_output(flag, &config_format));
}

/// The process-wide resolved output format (Table until initialized).
pub fn output_format() -> OutputFormat {
    *OUTPUT_FORMAT.get().unwrap_or(&OutputFormat::Table)
}

pub fn print_list<T: serde::Serialize + tabled::Tabled>(rows: &[T], format: OutputFormat) {
    match format {
        OutputFormat::Table => print_table(rows),
        OutputFormat::Json => {
            println!("{}", serde_json::to_string_pretty(rows).unwrap_or_default());
        }
    }
}

/// Pretty-print an untyped JSON payload (raw-response list commands).
pub fn print_raw_json(value: &serde_json::Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_default()
    );
}

/// Confirm a destructive operation.
///
/// `yes` (`--yes`) skips the prompt. Without a TTY the command refuses
/// instead of silently proceeding, so CI and piped scripts cannot delete
/// by accident (spec §C).
pub fn confirm_destructive(target: &str, yes: bool) -> crate::error::Result<()> {
    confirm_destructive_tty(
        std::io::IsTerminal::is_terminal(&std::io::stdin()),
        target,
        yes,
    )
}

/// `confirm_destructive` with the TTY check injected; test seam.
pub fn confirm_destructive_tty(is_tty: bool, target: &str, yes: bool) -> crate::error::Result<()> {
    if yes {
        return Ok(());
    }
    if !is_tty {
        return Err(crate::error::VtCliError::SafetyRefusal(format!(
            "refusing to delete {target}"
        )));
    }
    let confirmed = dialoguer::Confirm::new()
        .with_prompt(format!("Delete {target}?"))
        .default(false)
        .interact()?;
    if confirmed {
        Ok(())
    } else {
        eprintln!("Cancelled, nothing deleted.");
        Err(crate::error::VtCliError::Interrupted)
    }
}
