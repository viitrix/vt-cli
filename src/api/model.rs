//! Model API operations using ConnectRPC.
//!
//! All methods use ConnectRPC via VTClient to communicate with vt.service.v1.ModelService.
//!
//! Note: Inference server model types (LoadModelRequest, ModelInfo, etc.)
//! are now defined in generated proto types via cli/src/generated/inference.*

use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use tabled::Tabled;

use super::connect_client::VTClient;
use super::utils::deserialize_i64_flex;
use crate::error::Result;

// ============== Request Types ==============

#[derive(Debug, Clone, Serialize, Default)]
pub struct CreateModelRequest {
    #[serde(rename = "modelname")]
    pub name: String,
    #[serde(rename = "modeltype")]
    pub model_type: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub framework: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ModelFilter {
    pub page: Option<u32>,
    pub page_size: Option<u32>,
    pub model_type: Option<i32>,
    pub name: Option<String>,
    pub include_pretrained: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct UpdateModelRequest {
    #[serde(rename = "modelname", skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

// ============== Response Types ==============

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Model {
    #[serde(rename = "id", alias = "modelid")]
    pub id: String,
    // Server may send modelname (legacy) or name; either must deserialize.
    #[serde(default, alias = "modelname", alias = "Name")]
    pub name: String,
    #[serde(rename = "type", alias = "modeltype", default)]
    pub model_type: i32,
    #[serde(rename = "typeName", alias = "modeltypename", default)]
    pub model_type_name: Option<String>,
    #[serde(default)]
    pub framework: Framework,
    #[serde(default)]
    pub origin: Origin,
    #[serde(rename = "isPreset", alias = "ispreset", default)]
    pub is_preset: i32,
    #[serde(
        rename = "createdAt",
        alias = "createAt",
        alias = "updatetime",
        default,
        deserialize_with = "deserialize_i64_flex"
    )]
    pub created_at: i64,
    #[serde(rename = "versionNum", alias = "versionCount", default)]
    pub version_count: i32,
    #[serde(default)]
    pub newversion: Option<serde_json::Value>,
    #[serde(default)]
    pub state: i32,
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

/// Framework type that can be deserialized from either string or integer
#[derive(Debug, Clone, Default, Serialize)]
pub enum Framework {
    #[default]
    Unknown,
    Yolo,
    Pytorch,
    Tensorflow,
    Other(String),
}

impl<'de> Deserialize<'de> for Framework {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::{self, Visitor};

        struct FrameworkVisitor;
        impl<'de> Visitor<'de> for FrameworkVisitor {
            type Value = Framework;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a string or integer framework value")
            }

            fn visit_str<E>(self, v: &str) -> std::result::Result<Framework, E>
            where
                E: de::Error,
            {
                Ok(match v.to_lowercase().as_str() {
                    "yolo" => Framework::Yolo,
                    "pytorch" => Framework::Pytorch,
                    "tensorflow" => Framework::Tensorflow,
                    other => Framework::Other(other.to_string()),
                })
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Framework, E>
            where
                E: de::Error,
            {
                Ok(match v {
                    0 => Framework::Yolo,
                    1 => Framework::Pytorch,
                    2 => Framework::Tensorflow,
                    other => Framework::Other(format!("framework_{}", other)),
                })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Framework, E>
            where
                E: de::Error,
            {
                self.visit_i64(v as i64)
            }
        }

        deserializer.deserialize_any(FrameworkVisitor)
    }
}

impl std::fmt::Display for Framework {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Framework::Unknown => write!(f, "unknown"),
            Framework::Yolo => write!(f, "yolo"),
            Framework::Pytorch => write!(f, "pytorch"),
            Framework::Tensorflow => write!(f, "tensorflow"),
            Framework::Other(s) => write!(f, "{}", s),
        }
    }
}

/// Origin type that can be deserialized from either string or integer
#[derive(Debug, Clone, Default, Serialize)]
pub enum Origin {
    #[default]
    Unknown,
    Pretrained,
    Custom,
    Other(String),
}

impl<'de> Deserialize<'de> for Origin {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::{self, Visitor};

        struct OriginVisitor;
        impl<'de> Visitor<'de> for OriginVisitor {
            type Value = Origin;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a string or integer origin value")
            }

            fn visit_str<E>(self, v: &str) -> std::result::Result<Origin, E>
            where
                E: de::Error,
            {
                Ok(match v.to_lowercase().as_str() {
                    "pretrained" => Origin::Pretrained,
                    "custom" => Origin::Custom,
                    other => Origin::Other(other.to_string()),
                })
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Origin, E>
            where
                E: de::Error,
            {
                Ok(match v {
                    0 => Origin::Pretrained,
                    1 => Origin::Custom,
                    other => Origin::Other(format!("origin_{}", other)),
                })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Origin, E>
            where
                E: de::Error,
            {
                self.visit_i64(v as i64)
            }
        }

        deserializer.deserialize_any(OriginVisitor)
    }
}

impl std::fmt::Display for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Origin::Unknown => write!(f, "unknown"),
            Origin::Pretrained => write!(f, "pretrained"),
            Origin::Custom => write!(f, "custom"),
            Origin::Other(s) => write!(f, "{}", s),
        }
    }
}

impl Tabled for Model {
    const LENGTH: usize = 5;

    fn fields(&self) -> Vec<Cow<'_, str>> {
        vec![
            Cow::Borrowed(&self.id),
            Cow::Borrowed(&self.name),
            Cow::Owned(self.framework.to_string()),
            Cow::Owned(self.origin.to_string()),
            Cow::Owned(format_state(self.state)),
        ]
    }

    fn headers() -> Vec<Cow<'static, str>> {
        vec![
            Cow::Borrowed("ID"),
            Cow::Borrowed("Name"),
            Cow::Borrowed("Framework"),
            Cow::Borrowed("Origin"),
            Cow::Borrowed("State"),
        ]
    }
}

fn format_state(state: i32) -> String {
    match state {
        0 => "新建".to_string(),
        1 => "训练中".to_string(),
        2 => "已训练".to_string(),
        3 => "已发布".to_string(),
        _ => format!("未知({})", state),
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModelListResponse {
    #[serde(default)]
    pub models: Vec<Model>,
    #[serde(default)]
    pub total: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModelResponse {
    pub data: Model,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Pagination {
    #[serde(rename = "current", alias = "page")]
    pub page: u32,
    #[serde(rename = "pageSize", alias = "pagesize")]
    pub page_size: u32,
    pub total: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModelCreateResponse {
    pub id: String,
}

/// GPU information returned by the model service.
#[derive(Debug, Clone, Deserialize)]
pub struct GpuInfo {
    pub id: String,
    pub name: String,
    #[serde(rename = "memoryTotal", default)]
    pub memory_total: i32,
    #[serde(rename = "memoryUsed", default)]
    pub memory_used: i32,
    #[serde(default)]
    pub status: Option<String>,
}

// ============== Backend Model API ==============

pub struct ModelApi;

impl ModelApi {
    /// Create a model via ConnectRPC.
    pub async fn create(client: &VTClient, req: CreateModelRequest) -> Result<String> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Req {
            modelname: String,
            modeltype: i32,
            #[serde(skip_serializing_if = "Option::is_none")]
            framework: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            origin: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            description: Option<String>,
        }
        let request = Req {
            modelname: req.name,
            modeltype: req.model_type,
            framework: req.framework,
            origin: req.origin,
            description: req.description,
        };

        #[derive(serde::Deserialize)]
        struct IdResp {
            #[allow(dead_code)]
            success: bool,
            id: String,
        }
        let resp: IdResp = client
            .unary_call("vt.service.v1.ModelService", "CreateModel", &request)
            .await?;
        Ok(resp.id)
    }

    /// List models via ConnectRPC.
    pub async fn list(client: &VTClient, filter: ModelFilter) -> Result<ModelListResponse> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct ListReq {
            #[serde(skip_serializing_if = "Option::is_none")]
            page: Option<u32>,
            #[serde(skip_serializing_if = "Option::is_none")]
            page_size: Option<u32>,
            #[serde(skip_serializing_if = "Option::is_none")]
            modelname: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            modeltype: Option<i32>,
        }
        let request = ListReq {
            page: filter.page,
            page_size: filter.page_size,
            modelname: filter.name,
            modeltype: filter.model_type,
        };

        // Proto response wraps models in "data" and pagination in a sub-object.
        #[derive(serde::Deserialize)]
        struct ProtoListResp {
            #[serde(default)]
            data: Vec<Model>,
            #[serde(default)]
            pagination: Option<ProtoPagination>,
        }

        #[derive(serde::Deserialize)]
        struct ProtoPagination {
            #[serde(default)]
            total: u32,
        }

        let resp: ProtoListResp = client
            .unary_call("vt.service.v1.ModelService", "ListModels", &request)
            .await?;

        let total = resp.pagination.map(|p| p.total).unwrap_or(0);
        Ok(ModelListResponse {
            models: resp.data,
            total,
        })
    }

    /// Get a model by ID via ConnectRPC.
    pub async fn get(client: &VTClient, id: &str) -> Result<Model> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct GetReq {
            model_id: String,
        }
        let request = GetReq {
            model_id: id.to_string(),
        };

        #[derive(serde::Deserialize)]
        struct ModelResp {
            data: Model,
        }
        let resp: ModelResp = client
            .unary_call("vt.service.v1.ModelService", "GetModel", &request)
            .await?;
        Ok(resp.data)
    }

    /// Update a model via ConnectRPC.
    pub async fn update(client: &VTClient, id: &str, req: UpdateModelRequest) -> Result<()> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct UpdateReq {
            model_id: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            modelname: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            description: Option<String>,
        }
        let request = UpdateReq {
            model_id: id.to_string(),
            modelname: req.name,
            description: req.description,
        };
        let _: serde_json::Value = client
            .unary_call("vt.service.v1.ModelService", "UpdateModel", &request)
            .await?;
        Ok(())
    }

    /// Delete a model via ConnectRPC.
    pub async fn delete(client: &VTClient, id: &str) -> Result<()> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct DelReq {
            model_id: String,
        }
        let request = DelReq {
            model_id: id.to_string(),
        };
        let _: serde_json::Value = client
            .unary_call("vt.service.v1.ModelService", "DeleteModel", &request)
            .await?;
        Ok(())
    }

    /// Get idle GPUs via ConnectRPC.
    pub async fn get_idle_gpus(client: &VTClient) -> Result<Vec<GpuInfo>> {
        #[derive(serde::Deserialize)]
        struct GpuResp {
            #[allow(dead_code)]
            success: bool,
            data: Vec<GpuInfo>,
        }
        let resp: GpuResp = client
            .unary_call(
                "vt.service.v1.ModelService",
                "GetIdleGpus",
                &serde_json::json!({}),
            )
            .await?;
        Ok(resp.data)
    }
}

// ============== Version Types (for model versions) ==============

#[derive(Debug, Clone, Deserialize)]
pub struct ModelVersion {
    pub id: String,
    pub name: String,
    #[serde(default, deserialize_with = "deserialize_i64_flex")]
    pub created_at: i64,
    pub description: Option<String>,
}
