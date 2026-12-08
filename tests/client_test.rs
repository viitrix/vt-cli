use vt_cli::api::VTClient;

#[test]
fn test_client_normalizes_base_url() {
    let client = VTClient::from_server("http://localhost:1027", None).unwrap();
    assert_eq!(client.base_url(), "http://localhost:1027");
}

#[test]
fn test_client_strips_trailing_slash() {
    let client = VTClient::from_server("http://localhost:1027/", None).unwrap();
    assert_eq!(client.base_url(), "http://localhost:1027");
}

#[test]
fn test_client_strips_api_v1_suffix() {
    let client = VTClient::from_server("http://localhost:1027/api/v1", None).unwrap();
    assert_eq!(client.base_url(), "http://localhost:1027");
}
