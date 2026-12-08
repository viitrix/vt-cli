use vt_cli::error::VtCliError;
use vt_cli::output::ErrorCode;

#[test]
fn test_error_code_mapping() {
    assert_eq!(
        VtCliError::NotAuthenticated.error_code(),
        ErrorCode::AuthNotAuthenticated
    );
    assert_eq!(
        VtCliError::ModelNotFound("test".to_string()).error_code(),
        ErrorCode::ModelNotFound
    );
    assert_eq!(
        VtCliError::QueueFull.error_code(),
        ErrorCode::InferenceQueueFull
    );
}

#[test]
fn test_invalid_input_error() {
    let err = VtCliError::InvalidInput("test input".to_string());
    assert!(err.to_string().contains("Invalid input"));
}

#[test]
fn test_error_display() {
    let err = VtCliError::Api("test error".to_string());
    assert!(err.to_string().contains("API error"));
}

#[test]
fn exit_codes_map_to_scriptable_taxonomy() {
    assert_eq!(VtCliError::NotAuthenticated.exit_code(), 3);
    assert_eq!(VtCliError::Auth("bad".into()).exit_code(), 3);
    assert_eq!(VtCliError::ConnectRpc("boom".into()).exit_code(), 4);
    assert_eq!(VtCliError::NotFound("ds_1".into()).exit_code(), 5);
    assert_eq!(VtCliError::StreamNotFound("s1".into()).exit_code(), 5);
    assert_eq!(
        VtCliError::SafetyRefusal("refusing to delete x".into()).exit_code(),
        6
    );
    assert_eq!(
        VtCliError::Inference("boom".into(), "type".into()).exit_code(),
        7
    );
    assert_eq!(VtCliError::QueueFull.exit_code(), 7);
    assert_eq!(VtCliError::InferenceTimeout.exit_code(), 7);
    assert_eq!(VtCliError::Api("boom".into()).exit_code(), 1);
    assert_eq!(VtCliError::Interrupted.exit_code(), 1);
}
