//! Unit tests for VTClient (ConnectRPC client)

use vt_cli::api::connect_client::{ClientConfig, VTClient};
use vt_cli::error::VtCliError;

/// Test 1: Verify service URL construction
#[test]
fn test_service_url_construction() {
    let config = ClientConfig {
        base_url: "http://localhost:23027".to_string(),
        token: None,
        timeout: 30,
    };
    let client = VTClient::new(config).unwrap();
    let url = client.service_url("vt.service.v1.ModelService", "ListModels");
    assert_eq!(
        url,
        "http://localhost:23027/connect/vt.service.v1.ModelService/ListModels"
    );
}

/// Test 2: Verify service URL trims trailing slash from base_url
#[test]
fn test_service_url_trims_trailing_slash() {
    let config = ClientConfig {
        base_url: "http://localhost:23027/".to_string(),
        token: None,
        timeout: 30,
    };
    let client = VTClient::new(config).unwrap();
    let url = client.service_url("vt.service.v1.ModelService", "ListModels");
    assert_eq!(
        url,
        "http://localhost:23027/connect/vt.service.v1.ModelService/ListModels"
    );
}

/// Test 3: Verify default ClientConfig values
#[test]
fn test_client_default_config() {
    let config = ClientConfig::default();
    assert_eq!(config.base_url, "http://localhost:23027");
    assert!(config.token.is_none());
    assert_eq!(config.timeout, 30);
}

/// Test 4: Verify set_token updates the client configuration
#[test]
fn test_set_token() {
    let config = ClientConfig::default();
    let mut client = VTClient::new(config).unwrap();
    client.set_token("test-token".into());
    // If we got here without panic, the test passes
    // We can't directly check the token since it's private, but the method exists
}

/// Test 5: Verify service client methods are accessible
#[test]
fn test_service_clients_exist() {
    let config = ClientConfig::default();
    let client = VTClient::new(config).unwrap();

    // These should all return without error
    let _model_client = client.model();
    let _dataset_client = client.dataset();
    let _training_client = client.training();
}

/// Test 6: Verify ConnectRPC error parsing with mock server
#[tokio::test]
async fn test_unary_call_connectrpc_error_parsing() {
    let mut server = mockito::Server::new_async().await;

    // Mock a ConnectRPC error response
    let mock = server
        .mock("POST", "/connect/vt.service.v1.ModelService/ListModels")
        .with_status(401)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"unauthenticated","message":"Token expired"}"#)
        .create_async()
        .await;

    let config = ClientConfig {
        base_url: server.url(),
        token: None,
        timeout: 30,
    };
    let client = VTClient::new(config).unwrap();

    let result = client
        .unary_call::<serde_json::Value, serde_json::Value>(
            "vt.service.v1.ModelService",
            "ListModels",
            &serde_json::json!({}),
        )
        .await;

    assert!(result.is_err());
    let err = result.unwrap_err();
    let err_msg = err.to_string();
    assert!(
        err_msg.contains("Token expired"),
        "Error message should contain 'Token expired', got: {}",
        err_msg
    );

    mock.assert_async().await;
}

/// Test 7: Verify HTTP error parsing with non-JSON response
#[tokio::test]
async fn test_unary_call_http_error_parsing() {
    let mut server = mockito::Server::new_async().await;

    // Mock an HTTP 500 error with non-JSON body
    let mock = server
        .mock("POST", "/connect/vt.service.v1.ModelService/ListModels")
        .with_status(500)
        .with_body("Internal Server Error")
        .create_async()
        .await;

    let config = ClientConfig {
        base_url: server.url(),
        token: None,
        timeout: 30,
    };
    let client = VTClient::new(config).unwrap();

    let result = client
        .unary_call::<serde_json::Value, serde_json::Value>(
            "vt.service.v1.ModelService",
            "ListModels",
            &serde_json::json!({}),
        )
        .await;

    assert!(result.is_err());
    let err = result.unwrap_err();
    let err_msg = err.to_string();
    assert!(
        err_msg.contains("500"),
        "Error message should contain '500', got: {}",
        err_msg
    );

    mock.assert_async().await;
}

/// Test 8: Verify successful unary call with mock server
#[tokio::test]
async fn test_unary_call_success() {
    let mut server = mockito::Server::new_async().await;

    // Mock a successful response
    let mock = server
        .mock("POST", "/connect/vt.service.v1.ModelService/ListModels")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"id":"123","name":"test-model"}"#)
        .match_body(mockito::Matcher::JsonString(r#"{}"#.to_string()))
        .create_async()
        .await;

    let config = ClientConfig {
        base_url: server.url(),
        token: None,
        timeout: 30,
    };
    let client = VTClient::new(config).unwrap();

    let result = client
        .unary_call::<serde_json::Value, serde_json::Value>(
            "vt.service.v1.ModelService",
            "ListModels",
            &serde_json::json!({}),
        )
        .await;

    assert!(result.is_ok());
    let response = result.unwrap();
    assert_eq!(response.get("id").unwrap().as_str().unwrap(), "123");
    assert_eq!(
        response.get("name").unwrap().as_str().unwrap(),
        "test-model"
    );

    mock.assert_async().await;
}

/// Test 9: connect-rpc `not_found` error code must map to VtCliError::NotFound (exit 5)
#[tokio::test]
async fn unary_call_maps_connectrpc_not_found_to_notfound() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/connect/vt.service.v1.ModelService/ListModels")
        .with_status(404)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"not_found","message":"Dataset not found"}"#)
        .create_async()
        .await;
    let client = VTClient::new(ClientConfig {
        base_url: server.url(),
        token: None,
        timeout: 30,
    })
    .unwrap();
    let err: VtCliError = client
        .unary_call::<_, serde_json::Value>(
            "vt.service.v1.ModelService",
            "ListModels",
            &serde_json::json!({}),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, VtCliError::NotFound(_)), "{err}");
    assert!(err.to_string().contains("Dataset not found"));
    mock.assert_async().await;
}

/// Test 10: HTTP 404 without a parseable connect-rpc body must also map to NotFound
#[tokio::test]
async fn unary_call_maps_http404_without_body_to_notfound() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("POST", "/connect/vt.service.v1.ModelService/ListModels")
        .with_status(404)
        .with_header("content-type", "text/plain")
        .with_body("nope")
        .create_async()
        .await;
    let client = VTClient::new(ClientConfig {
        base_url: server.url(),
        token: None,
        timeout: 30,
    })
    .unwrap();
    let err: VtCliError = client
        .unary_call::<_, serde_json::Value>(
            "vt.service.v1.ModelService",
            "ListModels",
            &serde_json::json!({}),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, VtCliError::NotFound(_)), "{err}");
}
