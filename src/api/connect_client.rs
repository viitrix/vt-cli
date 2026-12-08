//! ConnectRPC client for VT Backend services.

use crate::error::{Result, VtCliError};
use serde::de::DeserializeOwned;

/// ConnectRPC error response from the server.
#[derive(serde::Deserialize)]
struct ConnectRpcError {
    code: String,
    message: String,
}

/// Configuration for VT backend ConnectRPC client.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub base_url: String,
    pub token: Option<String>,
    pub timeout: u64,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            base_url: "http://localhost:23027".to_string(),
            token: None,
            timeout: 30,
        }
    }
}

/// Per-request timeout for dataset uploads/imports. The backend runs the full
/// import (decompress + parse + write) inside the MergeChunks RPC, which for
/// multi-GB datasets can take far longer than a normal API call.
const REQUEST_TIMEOUT_SECS: u64 = 3600;

/// VT backend ConnectRPC client.
#[derive(Clone)]
pub struct VTClient {
    http: reqwest::Client,
    config: ClientConfig,
}

impl VTClient {
    pub fn new(config: ClientConfig) -> Result<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(config.timeout))
            .timeout(std::time::Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .build()
            .map_err(VtCliError::Network)?;
        Ok(Self { http, config })
    }

    pub fn from_server(server: &str, token: Option<&str>) -> Result<Self> {
        Self::new(ClientConfig {
            base_url: server
                .trim_end_matches('/')
                .trim_end_matches("/api/v1")
                .to_string(),
            token: token.map(|t| t.to_string()),
            timeout: 30,
        })
    }

    pub fn set_token(&mut self, token: String) {
        self.config.token = Some(token);
    }

    /// Get the base URL of the server.
    pub fn base_url(&self) -> &str {
        &self.config.base_url
    }

    /// Get the bearer token, if any.
    pub fn token(&self) -> Option<&str> {
        self.config.token.as_deref()
    }

    /// Build the ConnectRPC endpoint URL.
    pub fn service_url(&self, service: &str, method: &str) -> String {
        format!(
            "{}/connect/{}/{}",
            self.config.base_url.trim_end_matches('/'),
            service,
            method
        )
    }

    /// Make a ConnectRPC unary call using JSON encoding (Connect protocol).
    pub async fn unary_call<Req: serde::Serialize, Res: DeserializeOwned>(
        &self,
        service: &str,
        method: &str,
        request: &Req,
    ) -> Result<Res> {
        let url = self.service_url(service, method);
        let mut builder = self
            .http
            .post(&url)
            .header("Content-Type", "application/json")
            .header("Connect-Protocol-Version", "1")
            .header(
                "X-Agent-Source",
                std::env::var("VT_AGENT_SOURCE").unwrap_or_else(|_| "harness".to_string()),
            );

        if let Some(ref token) = self.config.token {
            builder = builder.bearer_auth(token);
        }

        let response = builder
            .json(request)
            .send()
            .await
            .map_err(VtCliError::Network)?;

        let status = response.status();
        if status.is_client_error() || status.is_server_error() {
            let body = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());
            if let Ok(err) = serde_json::from_str::<ConnectRpcError>(&body) {
                if err.code == "not_found" {
                    return Err(VtCliError::NotFound(err.message));
                }
                return Err(VtCliError::ConnectRpc(err.message));
            }
            if status == reqwest::StatusCode::NOT_FOUND {
                return Err(VtCliError::NotFound(format!("HTTP 404: {body}")));
            }
            return Err(VtCliError::Api(format!("HTTP {}: {}", status, body)));
        }

        response.json::<Res>().await.map_err(VtCliError::Network)
    }

    /// Access auth service methods.
    pub fn auth(&self) -> AuthServiceClient<'_> {
        AuthServiceClient { client: self }
    }

    /// Access model service methods.
    pub fn model(&self) -> ModelServiceClient<'_> {
        ModelServiceClient { client: self }
    }

    /// Access dataset service methods.
    pub fn dataset(&self) -> DatasetServiceClient<'_> {
        DatasetServiceClient { client: self }
    }

    /// Access training service methods.
    pub fn training(&self) -> TrainingServiceClient<'_> {
        TrainingServiceClient { client: self }
    }
}

const AUTH_SERVICE: &str = "vt.service.v1.AuthService";
const MODEL_SERVICE: &str = "vt.service.v1.ModelService";
const DATASET_SERVICE: &str = "vt.service.v1.DatasetService";
const TRAINING_SERVICE: &str = "vt.service.v1.TrainingService";
pub const PIPELINE_SERVICE: &str = "vt.service.v1.PipelineService";

pub struct AuthServiceClient<'a> {
    client: &'a VTClient,
}

impl<'a> AuthServiceClient<'a> {
    pub async fn login<T: DeserializeOwned>(&self, request: &impl serde::Serialize) -> Result<T> {
        self.client.unary_call(AUTH_SERVICE, "Login", request).await
    }

    pub async fn logout<T: DeserializeOwned>(&self, request: &impl serde::Serialize) -> Result<T> {
        self.client
            .unary_call(AUTH_SERVICE, "Logout", request)
            .await
    }

    pub async fn create_api_key<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(AUTH_SERVICE, "CreateApiKey", request)
            .await
    }

    pub async fn list_api_keys<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(AUTH_SERVICE, "ListApiKeys", request)
            .await
    }

    pub async fn get_current_user<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(AUTH_SERVICE, "GetCurrentUser", request)
            .await
    }
}

pub struct ModelServiceClient<'a> {
    client: &'a VTClient,
}

impl<'a> ModelServiceClient<'a> {
    pub async fn list_models<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(MODEL_SERVICE, "ListModels", request)
            .await
    }

    pub async fn get_model<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(MODEL_SERVICE, "GetModel", request)
            .await
    }

    pub async fn create_model<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(MODEL_SERVICE, "CreateModel", request)
            .await
    }

    pub async fn update_model<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(MODEL_SERVICE, "UpdateModel", request)
            .await
    }

    pub async fn delete_model<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(MODEL_SERVICE, "DeleteModel", request)
            .await
    }

    pub async fn get_idle_gpus<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(MODEL_SERVICE, "GetIdleGpus", request)
            .await
    }
}

pub struct DatasetServiceClient<'a> {
    client: &'a VTClient,
}

impl<'a> DatasetServiceClient<'a> {
    pub async fn list_datasets<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(DATASET_SERVICE, "ListDatasets", request)
            .await
    }

    pub async fn get_dataset<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(DATASET_SERVICE, "GetDataset", request)
            .await
    }

    pub async fn create_dataset<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(DATASET_SERVICE, "CreateDataset", request)
            .await
    }

    pub async fn delete_dataset<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(DATASET_SERVICE, "DeleteDataset", request)
            .await
    }
}

pub struct TrainingServiceClient<'a> {
    client: &'a VTClient,
}

impl<'a> TrainingServiceClient<'a> {
    pub async fn create_training_job<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(TRAINING_SERVICE, "CreateTrainingJob", request)
            .await
    }

    pub async fn get_training_job<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(TRAINING_SERVICE, "GetTrainingJob", request)
            .await
    }

    pub async fn cancel_training_job<T: DeserializeOwned>(
        &self,
        request: &impl serde::Serialize,
    ) -> Result<T> {
        self.client
            .unary_call(TRAINING_SERVICE, "CancelTrainingJob", request)
            .await
    }
}
