//! Model Version API operations using ConnectRPC.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::path::Path;
use tabled::Tabled;

use super::connect_client::VTClient;
use crate::error::Result;

// ============== Request Types ==============

#[derive(Debug, Clone, Serialize)]
pub struct CreateVersionRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct VersionFilter {
    pub page: Option<u32>,
    pub page_size: Option<u32>,
    pub state: Option<i32>,
}

// ============== Response Types ==============

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelVersion {
    #[serde(rename = "id", alias = "_id")]
    pub id: String,
    #[serde(default)]
    pub model_id: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub state: i32,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub metrics: Option<super::TrainMetrics>,
    #[serde(default)]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub released_at: Option<DateTime<Utc>>,
}

impl Tabled for ModelVersion {
    const LENGTH: usize = 5;

    fn fields(&self) -> Vec<Cow<'_, str>> {
        let created = self
            .created_at
            .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_else(|| "-".to_string());
        vec![
            Cow::Owned(self.id.clone()),
            Cow::Owned(self.version.clone()),
            Cow::Owned(version_state_to_string(self.state)),
            Cow::Owned(self.description.clone().unwrap_or_default()),
            Cow::Owned(created),
        ]
    }

    fn headers() -> Vec<Cow<'static, str>> {
        vec![
            Cow::Borrowed("ID"),
            Cow::Borrowed("VERSION"),
            Cow::Borrowed("STATE"),
            Cow::Borrowed("DESCRIPTION"),
            Cow::Borrowed("CREATED"),
        ]
    }
}

pub fn version_state_to_string(state: i32) -> String {
    match state {
        0 => "draft".to_string(),
        1 => "training".to_string(),
        2 => "trained".to_string(),
        3 => "released".to_string(),
        _ => format!("unknown({})", state),
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct VersionListResponse {
    #[serde(default)]
    pub versions: Vec<ModelVersion>,
    #[serde(default)]
    pub total: u32,
}

// ============== ConnectRPC Response Types ==============

#[derive(Debug, Clone, Deserialize)]
struct ConnectVersionListResponse {
    #[serde(default)]
    data: Vec<ConnectVersionData>,
    #[serde(default)]
    pagination: Option<ConnectPagination>,
}

#[derive(Debug, Clone, Deserialize)]
struct ConnectVersionData {
    #[serde(default)]
    id: String,
    #[serde(default)]
    model_id: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    created_at: Option<i64>,
    #[serde(default)]
    updated_at: Option<i64>,
    #[serde(default)]
    is_released: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
struct ConnectVersionDetailResponse {
    #[allow(dead_code)]
    success: bool,
    data: ConnectVersionDetailData,
}

#[derive(Debug, Clone, Deserialize)]
struct ConnectVersionDetailData {
    #[serde(default)]
    id: String,
    #[serde(default)]
    model_id: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    created_at: Option<i64>,
    #[serde(default)]
    updated_at: Option<i64>,
    #[serde(default)]
    is_released: Option<bool>,
    #[serde(default)]
    trainstatus: Option<i32>,
    #[serde(default)]
    #[allow(dead_code)]
    releasestatus: Option<i32>,
}

#[derive(Debug, Clone, Deserialize)]
struct ConnectMessageResponse {
    #[allow(dead_code)]
    success: bool,
    #[serde(default)]
    #[allow(dead_code)]
    message: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct ConnectDownloadUrlResponse {
    #[serde(default)]
    url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct ConnectPagination {
    #[serde(default)]
    total: Option<u32>,
}

impl ConnectVersionData {
    fn into_model_version(self) -> ModelVersion {
        ModelVersion {
            id: self.id,
            model_id: self.model_id,
            version: self.version,
            state: status_to_state(&self.status),
            description: self.description,
            metrics: None,
            created_at: timestamp_to_datetime(self.created_at),
            released_at: if self.is_released.unwrap_or(false) {
                timestamp_to_datetime_opt(self.updated_at)
            } else {
                None
            },
        }
    }
}

impl ConnectVersionDetailData {
    fn into_model_version(self) -> ModelVersion {
        ModelVersion {
            id: self.id,
            model_id: self.model_id,
            version: self.version,
            state: self
                .trainstatus
                .or_else(|| status_to_state_opt(&self.status))
                .unwrap_or(0),
            description: self.description,
            metrics: None,
            created_at: timestamp_to_datetime(self.created_at),
            released_at: if self.is_released.unwrap_or(false) {
                timestamp_to_datetime_opt(self.updated_at)
            } else {
                None
            },
        }
    }
}

fn status_to_state(status: &str) -> i32 {
    match status {
        "draft" | "0" => 0,
        "training" | "1" => 1,
        "trained" | "2" => 2,
        "released" | "3" => 3,
        _ => status.parse().unwrap_or(0),
    }
}

fn status_to_state_opt(status: &str) -> Option<i32> {
    Some(status_to_state(status))
}

fn timestamp_to_datetime(ts: Option<i64>) -> Option<DateTime<Utc>> {
    ts.and_then(|t| DateTime::from_timestamp_millis(t * 1000))
}

fn timestamp_to_datetime_opt(ts: Option<i64>) -> Option<DateTime<Utc>> {
    ts.and_then(|t| DateTime::from_timestamp_millis(t * 1000))
}

const MODEL_SERVICE: &str = "vt.service.v1.ModelService";

// ============== API Operations ==============

pub struct VersionApi;

impl VersionApi {
    pub async fn create(
        client: &VTClient,
        model_id: &str,
        req: CreateVersionRequest,
    ) -> Result<ModelVersion> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct CreateVersionRpcRequest {
            model_id: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            description: Option<String>,
        }

        let rpc_req = CreateVersionRpcRequest {
            model_id: model_id.to_string(),
            description: req.description,
        };

        let resp: ConnectVersionDetailResponse = client
            .unary_call(MODEL_SERVICE, "CreateVersion", &rpc_req)
            .await?;

        Ok(resp.data.into_model_version())
    }

    pub async fn list(
        client: &VTClient,
        model_id: &str,
        _filter: VersionFilter,
    ) -> Result<VersionListResponse> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct ListVersionsRpcRequest {
            model_id: String,
        }

        let rpc_req = ListVersionsRpcRequest {
            model_id: model_id.to_string(),
        };

        let resp: ConnectVersionListResponse = client
            .unary_call(MODEL_SERVICE, "GetModelVersions", &rpc_req)
            .await?;

        let total = resp.pagination.and_then(|p| p.total).unwrap_or(0);
        Ok(VersionListResponse {
            versions: resp
                .data
                .into_iter()
                .map(|v| v.into_model_version())
                .collect(),
            total,
        })
    }

    pub async fn get(client: &VTClient, model_id: &str, version_id: &str) -> Result<ModelVersion> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct GetVersionRpcRequest {
            model_id: String,
            version_id: String,
        }

        let rpc_req = GetVersionRpcRequest {
            model_id: model_id.to_string(),
            version_id: version_id.to_string(),
        };

        let resp: ConnectVersionDetailResponse = client
            .unary_call(MODEL_SERVICE, "GetVersion", &rpc_req)
            .await?;

        Ok(resp.data.into_model_version())
    }

    pub async fn release(client: &VTClient, version_id: &str) -> Result<()> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct ReleaseVersionRpcRequest {
            version_id: String,
        }

        let rpc_req = ReleaseVersionRpcRequest {
            version_id: version_id.to_string(),
        };

        let _: ConnectMessageResponse = client
            .unary_call(MODEL_SERVICE, "ReleaseVersion", &rpc_req)
            .await?;

        Ok(())
    }

    pub async fn download(client: &VTClient, version_id: &str, output_path: &Path) -> Result<()> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct DownloadVersionRpcRequest {
            version_id: String,
        }

        let rpc_req = DownloadVersionRpcRequest {
            version_id: version_id.to_string(),
        };

        let resp: ConnectDownloadUrlResponse = client
            .unary_call(MODEL_SERVICE, "DownloadVersion", &rpc_req)
            .await?;

        let download_url = resp.url.ok_or_else(|| {
            crate::error::VtCliError::Api("No download URL available for this version".to_string())
        })?;

        // Resolve relative URLs against the server base URL
        let full_url = if download_url.starts_with('/') {
            format!(
                "{}{}",
                client.base_url().trim_end_matches('/'),
                download_url
            )
        } else {
            download_url
        };

        let http = reqwest::Client::new();
        let bytes = http.get(&full_url).send().await?.bytes().await?;

        tokio::fs::write(output_path, &bytes).await?;

        Ok(())
    }
}
