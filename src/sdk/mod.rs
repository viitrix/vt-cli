//! VT Client SDK
//!
//! Programmatic SDK for AI agents to interact with VT ML platform

use std::time::Duration;

use crate::api::connect_client::VTClient;
use crate::api::{
    DatasetApi, DatasetFilter, DatasetListResponse, GpuListResponse, InferenceClient, ModelApi,
    ModelFilter, ModelListResponse, StartTrainRequest, TrainApi,
};
use crate::config::Settings;
use crate::error::Result;
use crate::generated::{
    InferConfig, InferRequest, InferResponse, LoadModelRequest, LoadModelResponse, ModelInfo,
    ModelStatusResponse,
};

/// VT Client
pub struct VtClient {
    backend: VTClient,
    inference: InferenceClient,
    #[allow(dead_code)]
    config: VtClientConfig,
}

#[derive(Debug, Clone)]
pub struct VtClientConfig {
    pub server_url: String,
    pub inference_url: String,
    pub token: Option<String>,
    pub inference_api_key: Option<String>,
    pub timeout: Duration,
}

impl Default for VtClientConfig {
    fn default() -> Self {
        Self {
            server_url: String::new(),
            inference_url: String::new(),
            token: None,
            inference_api_key: None,
            timeout: Duration::from_secs(30),
        }
    }
}

impl VtClient {
    pub fn new(config: VtClientConfig) -> Result<Self> {
        let backend = VTClient::from_server(&config.server_url, config.token.as_deref())?;
        let inference =
            InferenceClient::new(&config.inference_url, config.inference_api_key.as_deref());
        Ok(Self {
            backend,
            inference,
            config,
        })
    }

    pub fn from_settings() -> Result<Self> {
        let settings = Settings::new()?;
        let config = VtClientConfig {
            server_url: settings.get_server()?,
            inference_url: settings.get_inference_server()?,
            token: settings.get_token().ok(),
            inference_api_key: settings.get_inference_api_key(),
            timeout: Duration::from_secs(30),
        };
        Self::new(config)
    }

    pub fn models(&self) -> ModelOps<'_> {
        ModelOps { client: self }
    }
    pub fn datasets(&self) -> DatasetOps<'_> {
        DatasetOps { client: self }
    }
    pub fn training(&self) -> TrainingOps<'_> {
        TrainingOps { client: self }
    }
    pub fn inference(&self) -> InferenceOps<'_> {
        InferenceOps { client: self }
    }
    pub fn server_models(&self) -> ServerModelOps<'_> {
        ServerModelOps { client: self }
    }
    pub fn inference_client(&self) -> &InferenceClient {
        &self.inference
    }
}

// Model Operations
pub struct ModelOps<'a> {
    client: &'a VtClient,
}

impl ModelOps<'_> {
    pub async fn list(&self, filter: ModelFilter) -> Result<ModelListResponse> {
        ModelApi::list(&self.client.backend, filter).await
    }

    pub async fn get(&self, id: &str) -> Result<crate::api::Model> {
        ModelApi::get(&self.client.backend, id).await
    }

    pub async fn delete(&self, id: &str) -> Result<()> {
        ModelApi::delete(&self.client.backend, id).await
    }
}

// Dataset Operations
pub struct DatasetOps<'a> {
    client: &'a VtClient,
}

impl DatasetOps<'_> {
    pub async fn list(&self, filter: DatasetFilter) -> Result<DatasetListResponse> {
        DatasetApi::list(&self.client.backend, filter).await
    }
}

// Training Operations
pub struct TrainingOps<'a> {
    client: &'a VtClient,
}

impl TrainingOps<'_> {
    pub async fn start(&self, request: StartTrainRequest) -> Result<String> {
        TrainApi::start(&self.client.backend, request).await
    }

    pub async fn gpus(&self) -> Result<GpuListResponse> {
        TrainApi::get_idle_gpu(&self.client.backend).await
    }
}

// Inference Operations
pub struct InferenceOps<'a> {
    client: &'a VtClient,
}

impl InferenceOps<'_> {
    pub async fn run(
        &self,
        model_id: &str,
        image_base64: &str,
        config: Option<InferConfig>,
    ) -> Result<InferResponse> {
        let request = InferRequest {
            model_id: model_id.to_string(),
            image_data: image_base64.as_bytes().to_vec(),
            config: config.into(),
            ..Default::default()
        };
        self.client.inference.infer(&request).await
    }

    pub async fn run_from_bytes(
        &self,
        model_id: &str,
        image_bytes: &[u8],
        config: Option<InferConfig>,
    ) -> Result<InferResponse> {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let image_base64 = STANDARD.encode(image_bytes);
        self.run(model_id, &image_base64, config).await
    }
}

// Inference Server Model Operations
pub struct ServerModelOps<'a> {
    client: &'a VtClient,
}

impl ServerModelOps<'_> {
    pub async fn list(&self) -> Result<Vec<ModelInfo>> {
        let response = self.client.inference.list_models().await?;
        Ok(response.models)
    }

    pub async fn load(&self, request: LoadModelRequest) -> Result<LoadModelResponse> {
        self.client.inference.load_model(&request).await
    }

    pub async fn load_from_url(
        &self,
        url: &str,
        model_id: Option<&str>,
    ) -> Result<LoadModelResponse> {
        use crate::generated::{model_source, ModelSource, ModelUrl};
        let source = ModelSource {
            source: Some(model_source::Source::Url(Box::new(ModelUrl {
                url: url.to_string(),
                ..Default::default()
            }))),
            ..Default::default()
        };
        let request = LoadModelRequest {
            source: Some(source).into(),
            model_id: model_id.map(|s| s.to_string()),
            ..Default::default()
        };
        self.client.inference.load_model(&request).await
    }

    pub async fn unload(&self, model_id: &str) -> Result<()> {
        self.client.inference.unload_model(model_id).await?;
        Ok(())
    }

    pub async fn status(&self, model_id: &str) -> Result<ModelStatusResponse> {
        self.client.inference.get_model_status(model_id).await
    }
}
