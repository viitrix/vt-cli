//! Dataset API operations using ConnectRPC.

use base64::Engine;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::io::Read;
use tabled::Tabled;

use super::connect_client::VTClient;
use super::utils::deserialize_i64_flex;
use crate::error::Result;

// ============== Request Types ==============

#[derive(Debug, Clone, Default)]
pub struct DatasetFilter {
    pub page: Option<u32>,
    pub page_size: Option<u32>,
    pub scene: Option<i32>,
    pub label_type: Option<i32>,
    pub name: Option<String>,
}

// ============== Response Types ==============

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dataset {
    #[serde(rename = "id", alias = "datacenterid")]
    pub id: String,
    /// Some list rows omit name; default empty so decode does not fail.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub scene: i32,
    #[serde(rename = "labelType", alias = "labeltype", default)]
    pub label_type: i32,
    #[serde(rename = "versions", alias = "labeltaskidlist", default)]
    pub versions: Vec<DatasetVersion>,
    #[serde(
        rename = "createdAt",
        alias = "time",
        default,
        deserialize_with = "deserialize_i64_flex"
    )]
    pub created_at: i64,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatasetVersion {
    #[serde(rename = "id", alias = "datasetid")]
    pub id: String,
    #[serde(alias = "taskname")]
    pub name: String,
    #[serde(rename = "imageCount", alias = "imgnumber", default)]
    pub image_count: i32,
    #[serde(rename = "labeledCount", alias = "islabel", default)]
    pub labeled_count: i32,
    #[serde(default)]
    pub status: i32,
    #[serde(default)]
    pub description: Option<String>,
}

/// Version info for table display (from ListVersions API).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatasetVersionInfo {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "imageCount", default)]
    pub image_count: i32,
    #[serde(rename = "labeledCount", default)]
    pub labeled_count: i32,
    #[serde(
        rename = "createdAt",
        default,
        deserialize_with = "deserialize_i64_flex"
    )]
    pub created_at: i64,
    /// Real on-disk base directory; admin callers only (unset otherwise).
    #[serde(rename = "storagePath", default)]
    pub storage_path: Option<String>,
}

/// Full version detail returned by DatasetService.GetVersion.
///
/// `status` is the release-workflow state: 1=unreleased, 2=pending review,
/// 3=released, 4=rejected (proto comments in dataset.proto).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatasetVersionDetail {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "datasetId", default)]
    pub dataset_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(rename = "isReleased", default)]
    pub is_released: Option<bool>,
    #[serde(default)]
    pub status: Option<i32>,
    #[serde(rename = "imageCount", default)]
    pub image_count: i32,
    #[serde(rename = "labeledCount", default)]
    pub labeled_count: i32,
    #[serde(
        rename = "createdAt",
        default,
        deserialize_with = "deserialize_i64_flex"
    )]
    pub created_at: i64,
    #[serde(
        rename = "updatedAt",
        default,
        deserialize_with = "deserialize_i64_flex"
    )]
    pub updated_at: i64,
    #[serde(rename = "auditUser", default)]
    pub audit_user: Option<String>,
    #[serde(rename = "auditRole", default)]
    pub audit_role: Option<String>,
    #[serde(
        rename = "auditTime",
        default,
        deserialize_with = "deserialize_i64_flex"
    )]
    pub audit_time: i64,
    #[serde(rename = "auditDesc", default)]
    pub audit_desc: Option<String>,
    /// Real on-disk base directory; admin callers only (unset otherwise).
    #[serde(rename = "storagePath", default)]
    pub storage_path: Option<String>,
}

impl DatasetVersionDetail {
    /// True when the release workflow marks this version published.
    /// Checks `status` first, falling back to the legacy `is_released` flag.
    pub fn is_released_version(&self) -> bool {
        self.status == Some(3) || self.is_released == Some(true)
    }

    /// Human-readable release status for display.
    pub fn status_label(&self) -> &'static str {
        match self.status {
            Some(1) => "unreleased",
            Some(2) => "pending review",
            Some(3) => "released",
            Some(4) => "rejected",
            _ if self.is_released == Some(true) => "released",
            _ => "unreleased",
        }
    }
}

impl Tabled for Dataset {
    const LENGTH: usize = 5;

    fn fields(&self) -> Vec<Cow<'_, str>> {
        let total_images: i32 = self.versions.iter().map(|v| v.image_count).sum();
        vec![
            Cow::Borrowed(&self.id),
            Cow::Owned(self.name.clone()),
            Cow::Owned(total_images.to_string()),
            Cow::Owned(self.versions.len().to_string()),
            Cow::Owned(
                DateTime::from_timestamp(self.created_at, 0)
                    .unwrap_or_else(Utc::now)
                    .format("%Y-%m-%d %H:%M")
                    .to_string(),
            ),
        ]
    }

    fn headers() -> Vec<Cow<'static, str>> {
        vec![
            Cow::Borrowed("ID"),
            Cow::Borrowed("NAME"),
            Cow::Borrowed("IMAGES"),
            Cow::Borrowed("VERSIONS"),
            Cow::Borrowed("CREATED"),
        ]
    }
}

impl Tabled for DatasetVersionInfo {
    const LENGTH: usize = 5;

    fn fields(&self) -> Vec<Cow<'_, str>> {
        vec![
            Cow::Owned(self.id.clone()),
            Cow::Owned(self.name.clone()),
            Cow::Owned(self.image_count.to_string()),
            Cow::Owned(self.labeled_count.to_string()),
            Cow::Owned(
                DateTime::from_timestamp(self.created_at, 0)
                    .unwrap_or_else(Utc::now)
                    .format("%Y-%m-%d %H:%M")
                    .to_string(),
            ),
        ]
    }

    fn headers() -> Vec<Cow<'static, str>> {
        vec![
            Cow::Borrowed("ID"),
            Cow::Borrowed("NAME"),
            Cow::Borrowed("IMAGES"),
            Cow::Borrowed("LABELED"),
            Cow::Borrowed("CREATED"),
        ]
    }
}

#[derive(Debug, Clone)]
pub struct DatasetListResponse {
    pub data: Vec<Dataset>,
    pub meta: PaginationMeta,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PaginationMeta {
    #[serde(default)]
    pub total: u32,
    #[serde(default)]
    pub page: u32,
    #[serde(default)]
    pub page_size: u32,
}

// ============== API Operations ==============

pub struct DatasetApi;

/// Upload complete response from merge endpoint.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UploadCompleteResponse {
    #[serde(default)]
    success: bool,
}

/// Chunk size for file uploads (5 MB)
const CHUNK_SIZE: usize = 5 * 1024 * 1024;

impl DatasetApi {
    /// List datasets via ConnectRPC.
    pub async fn list(client: &VTClient, filter: DatasetFilter) -> Result<DatasetListResponse> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct ListReq {
            #[serde(skip_serializing_if = "Option::is_none")]
            page: Option<u32>,
            #[serde(skip_serializing_if = "Option::is_none")]
            page_size: Option<u32>,
            #[serde(skip_serializing_if = "Option::is_none")]
            name: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            scene: Option<i32>,
            #[serde(skip_serializing_if = "Option::is_none")]
            label_type: Option<i32>,
        }
        let request = ListReq {
            page: filter.page,
            page_size: filter.page_size,
            name: filter.name,
            scene: filter.scene,
            label_type: filter.label_type,
        };

        #[derive(serde::Deserialize)]
        struct ProtoPagination {
            #[serde(default)]
            total: u32,
            #[serde(default)]
            page: u32,
            #[serde(default)]
            page_size: u32,
        }
        #[derive(serde::Deserialize)]
        struct ProtoListResp {
            #[serde(default)]
            data: Vec<Dataset>,
            #[serde(default)]
            pagination: Option<ProtoPagination>,
        }
        let resp: ProtoListResp = client
            .unary_call("vt.service.v1.DatasetService", "ListDatasets", &request)
            .await?;
        Ok(DatasetListResponse {
            data: resp.data,
            meta: resp
                .pagination
                .map(|p| PaginationMeta {
                    total: p.total,
                    page: p.page,
                    page_size: p.page_size,
                })
                .unwrap_or_default(),
        })
    }

    /// Get a dataset by ID via ConnectRPC.
    pub async fn get(client: &VTClient, id: &str) -> Result<Dataset> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct GetReq {
            dataset_id: String,
        }
        let request = GetReq {
            dataset_id: id.to_string(),
        };
        #[derive(serde::Deserialize)]
        struct DatasetResp {
            data: Dataset,
        }
        let resp: DatasetResp = client
            .unary_call("vt.service.v1.DatasetService", "GetDataset", &request)
            .await?;
        Ok(resp.data)
    }

    /// Create a dataset via ConnectRPC. Returns the new dataset ID.
    ///
    /// Maps the CLI short-hand label types (0=detection, 1=classification,
    /// 2=segmentation) to the backend's 1200/1100/1300 codes; values
    /// >= 1000 are passed through unchanged.
    pub async fn create(
        client: &VTClient,
        name: &str,
        scene: i32,
        label_type: i32,
        description: Option<&str>,
    ) -> Result<String> {
        let mapped_label_type = match label_type {
            0 => 1200,
            1 => 1100,
            2 => 1300,
            other => other,
        };
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct CreateReq {
            name: String,
            scene: i32,
            label_type: i32,
            #[serde(skip_serializing_if = "Option::is_none")]
            description: Option<String>,
        }
        let request = CreateReq {
            name: name.to_string(),
            scene,
            label_type: mapped_label_type,
            description: description.map(|s| s.to_string()),
        };
        #[derive(serde::Deserialize)]
        struct IdResp {
            #[serde(default)]
            id: String,
        }
        let resp: IdResp = client
            .unary_call("vt.service.v1.DatasetService", "CreateDataset", &request)
            .await?;
        Ok(resp.id)
    }

    /// Create a dataset version via ConnectRPC. Returns the new version ID.
    pub async fn create_version(client: &VTClient, dataset_id: &str, name: &str) -> Result<String> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct CreateVersionReq {
            dataset_id: String,
            name: String,
        }
        #[derive(serde::Deserialize)]
        struct IdResp {
            #[serde(default)]
            id: String,
        }
        let request = CreateVersionReq {
            dataset_id: dataset_id.to_string(),
            name: name.to_string(),
        };
        let resp: IdResp = client
            .unary_call("vt.service.v1.DatasetService", "CreateVersion", &request)
            .await?;
        Ok(resp.id)
    }

    /// Get a dataset version's full detail via ConnectRPC.
    pub async fn get_version(
        client: &VTClient,
        dataset_id: &str,
        version_id: &str,
    ) -> Result<DatasetVersionDetail> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct GetVersionReq {
            dataset_id: String,
            version_id: String,
        }
        let request = GetVersionReq {
            dataset_id: dataset_id.to_string(),
            version_id: version_id.to_string(),
        };
        #[derive(serde::Deserialize)]
        struct VersionResp {
            data: DatasetVersionDetail,
        }
        let resp: VersionResp = client
            .unary_call("vt.service.v1.DatasetService", "GetVersion", &request)
            .await?;
        Ok(resp.data)
    }

    /// Delete a dataset version via ConnectRPC. The backend removes the
    /// version and its label-task data; it does NOT guard released versions,
    /// so the CLI warns/confirm before calling this.
    pub async fn delete_version(
        client: &VTClient,
        dataset_id: &str,
        version_id: &str,
    ) -> Result<()> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct DelVersionReq {
            dataset_id: String,
            version_id: String,
        }
        let request = DelVersionReq {
            dataset_id: dataset_id.to_string(),
            version_id: version_id.to_string(),
        };
        let _: serde_json::Value = client
            .unary_call("vt.service.v1.DatasetService", "DeleteVersion", &request)
            .await?;
        Ok(())
    }

    /// List versions of a dataset via ConnectRPC.
    pub async fn list_versions(
        client: &VTClient,
        dataset_id: &str,
        page: u32,
        page_size: u32,
    ) -> Result<Vec<DatasetVersionInfo>> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct ListVersionsReq {
            dataset_id: String,
            page: u32,
            page_size: u32,
        }
        let request = ListVersionsReq {
            dataset_id: dataset_id.to_string(),
            page,
            page_size,
        };
        #[derive(serde::Deserialize)]
        struct ListVersionsResp {
            #[serde(default)]
            data: Vec<DatasetVersionInfo>,
        }
        let resp: ListVersionsResp = client
            .unary_call("vt.service.v1.DatasetService", "ListVersions", &request)
            .await?;
        Ok(resp.data)
    }

    /// Delete a dataset via ConnectRPC.
    pub async fn delete(client: &VTClient, id: &str) -> Result<()> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct DelReq {
            dataset_id: String,
        }
        let request = DelReq {
            dataset_id: id.to_string(),
        };
        let _: serde_json::Value = client
            .unary_call("vt.service.v1.DatasetService", "DeleteDataset", &request)
            .await?;
        Ok(())
    }

    /// Import data into an existing dataset version via chunked upload + merge.
    ///
    /// Streams the archive in chunks from disk instead of loading it fully
    /// into memory, so multi-GB archives can be imported.
    pub async fn import(
        client: &VTClient,
        dataset_id: &str,
        version_id: &str,
        file_path: &std::path::Path,
    ) -> Result<()> {
        let filename = file_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "upload.zip".to_string());

        let file = std::fs::File::open(file_path)?;
        let file_len = file.metadata()?.len();
        let total_chunks = file_len.div_ceil(CHUNK_SIZE as u64).max(1) as u32;
        let upload_id = uuid::Uuid::new_v4().to_string();

        let mut reader = std::io::BufReader::new(file);
        let mut buf = vec![0u8; CHUNK_SIZE];

        for chunk_index in 0..total_chunks {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            #[derive(serde::Serialize)]
            #[serde(rename_all = "camelCase")]
            struct UploadChunkReq {
                upload_id: String,
                chunk_index: u32,
                total_chunks: u32,
                data: String,
                filename: String,
            }
            let request = UploadChunkReq {
                upload_id: upload_id.clone(),
                chunk_index,
                total_chunks,
                data: base64::engine::general_purpose::STANDARD.encode(&buf[..n]),
                filename: filename.clone(),
            };
            let _: serde_json::Value = client
                .unary_call("vt.service.v1.UploadService", "UploadChunk", &request)
                .await?;
        }

        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct MergeReq {
            upload_id: String,
            filename: String,
            total_chunks: u32,
            dataset_id: String,
            label_task_id: String,
        }
        let merge_request = MergeReq {
            upload_id,
            filename,
            total_chunks,
            dataset_id: dataset_id.to_string(),
            label_task_id: version_id.to_string(),
        };
        let merge_resp: UploadCompleteResponse = client
            .unary_call("vt.service.v1.UploadService", "MergeChunks", &merge_request)
            .await?;

        if !merge_resp.success {
            return Err(crate::error::VtCliError::Api("Import failed".to_string()));
        }

        Ok(())
    }

    /// Upload a dataset file via ConnectRPC (convenience: create + version + import).
    pub async fn upload(
        client: &VTClient,
        file_path: &std::path::Path,
        name: Option<&str>,
        scene: i32,
        label_type: i32,
    ) -> Result<Dataset> {
        let filename = file_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "upload.zip".to_string());

        let dataset_name = match name {
            Some(n) => n.to_string(),
            None => filename
                .rsplit_once('.')
                .map(|(n, _)| n)
                .unwrap_or(&filename)
                .to_string(),
        };

        let unique_name = format!(
            "{}_{}",
            dataset_name,
            &uuid::Uuid::new_v4().to_string()[..8]
        );

        let dataset_id = DatasetApi::create(client, &unique_name, scene, label_type, None).await?;
        let version_name = "v1".to_string();
        let label_task_id = DatasetApi::create_version(client, &dataset_id, &version_name).await?;
        DatasetApi::import(client, &dataset_id, &label_task_id, file_path).await?;
        DatasetApi::get(client, &dataset_id).await
    }
}
