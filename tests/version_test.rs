use clap::Parser;

use vt_cli::api::{CreateVersionRequest, VersionFilter};

#[test]
fn test_create_version_request_serialization() {
    let req = CreateVersionRequest {
        description: Some("v1.0 release".to_string()),
    };
    let json = serde_json::to_string(&req).unwrap();
    assert!(json.contains("v1.0 release"));
}

#[test]
fn test_create_version_request_empty_description() {
    let req = CreateVersionRequest { description: None };
    let json = serde_json::to_string(&req).unwrap();
    // Should serialize without description field
    assert!(!json.contains("description"));
}

#[test]
fn test_version_filter_defaults() {
    let filter = VersionFilter::default();
    // Default::default() gives None for Option fields
    assert_eq!(filter.state, None);
    assert_eq!(filter.page, None);
    assert_eq!(filter.page_size, None);
}

#[test]
fn test_version_filter_with_values() {
    let filter = VersionFilter {
        page: Some(2),
        page_size: Some(50),
        state: Some(3),
    };
    assert_eq!(filter.page, Some(2));
    assert_eq!(filter.page_size, Some(50));
    assert_eq!(filter.state, Some(3));
}

#[test]
fn infer_stream_requires_video_and_model() {
    let err = match vt_cli::cli::Cli::try_parse_from([
        "vt-cli", "infer", "--url", "http://x", "stream", "clip.avi",
    ]) {
        Ok(_) => panic!("expected parse to fail without --model"),
        Err(e) => e,
    };
    assert!(err.to_string().contains("--model"));
}

#[test]
fn stream_subscribe_requires_stream_id() {
    let err = match vt_cli::cli::Cli::try_parse_from(["vt-cli", "stream", "subscribe"]) {
        Ok(_) => panic!("expected parse to fail without stream_id"),
        Err(e) => e,
    };
    assert!(err.to_string().contains("STREAM_ID"));
}

#[test]
fn dataset_version_create_accepts_description_without_short_flag_clash() {
    vt_cli::cli::Cli::try_parse_from([
        "vt-cli",
        "dataset",
        "version",
        "create",
        "--dataset",
        "d_1",
        "--name",
        "V1",
        "--description",
        "notes",
    ])
    .expect("version create must parse --dataset and --description together");
}
