use clap::Parser;

use vt_cli::cli::Cli;

#[test]
fn tune_start_requires_model_and_objective() {
    let err = match Cli::try_parse_from(["vt-cli", "tune", "start", "--dataset", "d"]) {
        Ok(_) => panic!("expected parse to fail without --model"),
        Err(e) => e,
    };
    assert!(err.to_string().contains("--model"));
}
