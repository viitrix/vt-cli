//! Tests for the destructive-command confirmation helper.

use vt_cli::error::VtCliError;
use vt_cli::output::confirm_destructive_tty;

#[test]
fn yes_flag_bypasses_confirmation_even_when_non_interactive() {
    confirm_destructive_tty(false, "dataset ds_1", true).unwrap();
}

#[test]
fn non_interactive_without_yes_is_refused() {
    let err = confirm_destructive_tty(false, "dataset ds_1", false).unwrap_err();
    assert!(matches!(err, VtCliError::SafetyRefusal(_)));
    assert!(
        err.to_string().contains("--yes"),
        "error must hint at --yes: {err}"
    );
}

#[test]
fn refusal_message_names_the_target() {
    let err = confirm_destructive_tty(false, "dataset ds_1", false).unwrap_err();
    assert!(
        err.to_string().contains("ds_1"),
        "error must name the target: {err}"
    );
}
