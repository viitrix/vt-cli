#[test]
fn workflow_json_deserializes_to_definition() {
    let req = vt_cli::cli::workflow::load_workflow_from_json(
        r#"{"steps":[{"id":"s1","block_type":"detect","inputs":{"modelId":{"stringValue":"m"}},"outputs":["detections"]}]}"#
    ).unwrap();
    assert_eq!(req.definition.as_option().unwrap().steps.len(), 1);
}
