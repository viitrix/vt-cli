use clap::Parser;
use vt_cli::cli::Cli;

fn main() {
    miette::set_panic_hook();
    // Completion protocol first: it must run before the async runtime starts
    // (completers block on their own single-threaded runtime, which tokio
    // forbids from inside an execution context) and exit before any output.
    vt_cli::cli::completions::complete_env();
    tracing_subscriber::fmt::init();
    real_main();
}

#[tokio::main]
async fn real_main() {
    let cli = Cli::parse();

    if let Err(err) = cli.run().await {
        let code = err.exit_code();
        // Debug on Report renders through miette's graphical handler.
        eprintln!("{:?}", miette::Report::new(err));
        std::process::exit(code);
    }
}
