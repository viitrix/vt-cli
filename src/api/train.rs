//! Training API operations using ConnectRPC.
//!
//! Endpoints:
//! - ModelService/StartTraining
//! - TrainingService/CancelTrainingJob
//! - TrainingService/GetTrainingJob
//! - ModelService/GetIdleGpus

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use tabled::Tabled;

use super::connect_client::VTClient;
use crate::error::Result;

// ============== Request Types ==============

/// Training deploy target, resolved to the backend's two deploy codes at the
/// API boundary (`StartTrainRequest::resolve` — the only mapping point).
/// Backend semantics (service/base/statuscode.py): deploymode 100=NPU with
/// specificdeploy selecting the device (102=ZN16/MLU220, 103=ZN04/AX630A);
/// deploymode 200=GPU server. There is no distinct CPU deploy mode — the
/// backend only distinguishes edge device vs server — so CPU maps to 200 too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum, serde::Serialize, serde::Deserialize)]
pub enum TargetDevice {
    Zn04,
    Zn16,
    #[default]
    Gpu,
    Cpu,
}

impl TargetDevice {
    /// (deploymode, specificdeploy) pair sent to the backend.
    pub fn resolve(self) -> (i32, i32) {
        match self {
            // ZN04: NPU (100) + ZN04 (103) — the pair that makes the backend
            // run the AX630 quant + ZN04 OTA repack after training.
            Self::Zn04 => (100, 103),
            // ZN16: NPU (100) + ZN16 (102) — MLU220 path.
            Self::Zn16 => (100, 102),
            Self::Gpu | Self::Cpu => (200, 1),
        }
    }

    /// Human-facing name for command echo output.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Zn04 => "ZN04 (AX630A edge box)",
            Self::Zn16 => "ZN16 (MLU220 edge box)",
            Self::Gpu => "GPU server",
            Self::Cpu => "CPU (inference server)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct StartTrainRequest {
    pub model_id: String,
    pub version_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dataset_id: Option<String>,
    pub target_device: TargetDevice,
    pub net_type: i32,
    pub gpu: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub epochs: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch_size: Option<i32>,
    #[serde(default)]
    pub origin: i32,
    #[serde(default)]
    pub workers: i32,
    #[serde(default)]
    pub resume: bool,
}

// ============== Response Types ==============

#[derive(Debug, Clone, Deserialize)]
pub struct TrainJob {
    #[serde(rename = "id", alias = "_id")]
    pub id: String,
    #[serde(default)]
    pub model_id: String,
    #[serde(default)]
    pub version_id: String,
    #[serde(default)]
    pub dataset_id: String,
    pub status: TrainState,
    #[serde(default)]
    pub progress: f32,
    #[serde(default)]
    pub current_epoch: u32,
    #[serde(default)]
    pub total_epochs: u32,
    #[serde(default)]
    pub metrics: Option<TrainMetrics>,
    #[serde(default)]
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TrainState {
    #[serde(alias = "pending")]
    Pending,
    #[serde(alias = "running", alias = "training")]
    Running,
    #[serde(alias = "completed", alias = "success")]
    Completed,
    #[serde(alias = "failed", alias = "error")]
    Failed,
    #[serde(alias = "stopped", alias = "cancelled", alias = "canceled")]
    Stopped,
}

impl std::fmt::Display for TrainState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TrainState::Pending => write!(f, "pending"),
            TrainState::Running => write!(f, "running"),
            TrainState::Completed => write!(f, "completed"),
            TrainState::Failed => write!(f, "failed"),
            TrainState::Stopped => write!(f, "stopped"),
        }
    }
}

impl Tabled for TrainJob {
    const LENGTH: usize = 5;

    fn fields(&self) -> Vec<Cow<'_, str>> {
        let id = if self.id.len() > 12 {
            format!("{}...", &self.id[..12])
        } else {
            self.id.clone()
        };
        vec![
            Cow::Owned(id),
            Cow::Owned(self.status.to_string()),
            Cow::Owned(format!("{}/{}", self.current_epoch, self.total_epochs)),
            Cow::Owned(format!("{:.1}%", self.progress * 100.0)),
            Cow::Owned(self.created_at.format("%Y-%m-%d %H:%M").to_string()),
        ]
    }

    fn headers() -> Vec<Cow<'static, str>> {
        vec![
            Cow::Borrowed("ID"),
            Cow::Borrowed("STATUS"),
            Cow::Borrowed("EPOCHS"),
            Cow::Borrowed("PROGRESS"),
            Cow::Borrowed("CREATED"),
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrainMetrics {
    #[serde(default)]
    pub loss: Option<f64>,
    #[serde(default)]
    pub accuracy: Option<f64>,
    #[serde(default)]
    pub precision: Option<f64>,
    #[serde(default)]
    pub recall: Option<f64>,
    #[serde(default)]
    pub f1_score: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GpuInfo {
    pub id: i32,
    pub name: String,
    #[serde(rename = "isFree", alias = "isfree")]
    pub is_free: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GpuListResponse {
    #[serde(default)]
    pub gpus: Vec<GpuInfo>,
    #[serde(default)]
    pub available: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TrainingJobResponse {
    pub data: TrainJob,
}

// ============== API Operations ==============

pub struct TrainApi;

impl StartTrainRequest {
    /// Build the `config.extra` map (string->string) the backend reads all
    /// training params from. Pure helper so the mapping is unit-testable
    /// without a live backend.
    pub fn build_extra(&self) -> std::collections::HashMap<String, String> {
        let (deploy_mode, specific_deploy) = self.target_device.resolve();
        let extra = serde_json::json!({
            "deploymode": deploy_mode.to_string(),
            "nettype": self.net_type.to_string(),
            "specificdeploy": specific_deploy.to_string(),
            "oaldataset": self.dataset_id.clone().unwrap_or_default(),
            "origin": self.origin.to_string(),
            "gpu": self.gpu.clone(),
            "batch_size": self.batch_size.unwrap_or(-1).to_string(),
            "workers": self.workers.to_string(),
            "epochs": self.epochs.unwrap_or(100).to_string(),
            "resume": self.resume.to_string()
        });
        serde_json::from_value(extra).unwrap_or_default()
    }
}

impl TrainApi {
    /// Start training via ConnectRPC (delegates to ModelService/StartTraining).
    pub async fn start(client: &VTClient, req: StartTrainRequest) -> Result<String> {
        // The server reads all training params from config.extra map
        let extra_map = req.build_extra();
        // vt.service.v1.TargetDevice wire values (UNSPECIFIED=0, ZN16=1,
        // ZN04=2, GPU=3). The enum, not the legacy pair, is canonical.
        let target_device_code = match req.target_device {
            TargetDevice::Zn04 => 2,
            TargetDevice::Zn16 => 1,
            TargetDevice::Gpu | TargetDevice::Cpu => 3,
        };

        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct StartReq {
            model_id: String,
            version_id: String,
            config: serde_json::Value,
        }

        let request = StartReq {
            model_id: req.model_id,
            version_id: req.version_id,
            config: serde_json::json!({
                "epochs": req.epochs.unwrap_or(100),
                // Canonical deploy target (vt.service.v1.TargetDevice).
                // Newer backends derive the pair from this; the extra pair
                // below keeps older backends working.
                "targetDevice": target_device_code,
                "extra": extra_map,
            }),
        };

        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct StartResp {
            #[serde(default)]
            success: bool,
            #[serde(default)]
            message: String,
            #[serde(default, alias = "jobId")]
            job_id: String,
        }

        let resp: StartResp = client
            .unary_call("vt.service.v1.ModelService", "StartTraining", &request)
            .await?;
        if !resp.success {
            // The backend rejects invalid datasets/versions with
            // success=false + an empty job id; surface the reason instead of
            // returning an empty id that callers would poll forever.
            return Err(crate::error::VtCliError::Api(if resp.message.is_empty() {
                "training start rejected".to_string()
            } else {
                resp.message
            }));
        }
        Ok(resp.job_id)
    }

    /// Stop a training job via ConnectRPC.
    pub async fn stop(client: &VTClient, job_id: &str) -> Result<()> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct CancelReq {
            job_id: String,
        }

        let request = CancelReq {
            job_id: job_id.to_string(),
        };

        let _: serde_json::Value = client
            .unary_call(
                "vt.service.v1.TrainingService",
                "CancelTrainingJob",
                &request,
            )
            .await?;
        Ok(())
    }

    /// Get training job status via ConnectRPC.
    pub async fn status(client: &VTClient, job_id: &str) -> Result<TrainJob> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct GetReq {
            job_id: String,
        }

        let request = GetReq {
            job_id: job_id.to_string(),
        };

        // Bridge struct matching the proto TrainingJobData response
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ProtoTrainingJob {
            #[serde(default)]
            id: String,
            #[serde(default)]
            model_version_id: String,
            #[serde(default)]
            status: String,
            #[serde(default)]
            error_message: Option<String>,
            #[serde(default)]
            created_at: Option<i64>,
        }

        #[derive(Deserialize)]
        struct JobResp {
            data: ProtoTrainingJob,
        }

        let resp: JobResp = client
            .unary_call("vt.service.v1.TrainingService", "GetTrainingJob", &request)
            .await?;
        let job = resp.data;

        Ok(TrainJob {
            id: job.id,
            model_id: String::new(),
            version_id: job.model_version_id,
            dataset_id: String::new(),
            status: match job.status.to_lowercase().as_str() {
                "running" | "training" => TrainState::Running,
                "completed" | "success" => TrainState::Completed,
                "failed" | "error" => TrainState::Failed,
                "stopped" | "cancelled" | "canceled" => TrainState::Stopped,
                _ => TrainState::Pending,
            },
            progress: 0.0,
            current_epoch: 0,
            total_epochs: 0,
            metrics: None,
            created_at: job
                .created_at
                .and_then(|ts| DateTime::from_timestamp(ts, 0))
                .unwrap_or_default(),
            error: job.error_message,
        })
    }

    /// Get idle GPUs via ConnectRPC (delegates to ModelService/GetIdleGpus).
    pub async fn get_idle_gpu(client: &VTClient) -> Result<GpuListResponse> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ProtoGpuInfo {
            #[serde(default)]
            id: String,
            #[serde(default)]
            name: String,
            #[serde(default)]
            status: String,
        }

        #[derive(Deserialize)]
        struct GpuResp {
            #[serde(default)]
            data: Vec<ProtoGpuInfo>,
        }

        let resp: GpuResp = client
            .unary_call(
                "vt.service.v1.ModelService",
                "GetIdleGpus",
                &serde_json::json!({}),
            )
            .await?;

        let gpus: Vec<GpuInfo> = resp
            .data
            .into_iter()
            .map(|g| {
                let is_free = if g.status == "free" { 1 } else { 0 };
                GpuInfo {
                    id: g.id.parse().unwrap_or(0),
                    name: g.name,
                    is_free,
                }
            })
            .collect();
        let available = gpus.iter().filter(|g| g.is_free == 1).count() as u32;
        Ok(GpuListResponse { gpus, available })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deserialization test: "free" status → is_free = 1
    #[test]
    fn test_api_response_free_gpu() {
        let json = r#"{"data":[{"id":"0","name":"GPU_0","status":"free"}]}"#;
        #[derive(serde::Deserialize)]
        struct Resp {
            data: Vec<serde_json::Value>,
        }
        let resp: Resp = serde_json::from_str(json).unwrap();
        let gpu = &resp.data[0];
        assert_eq!(gpu["status"], "free");
        let is_free = if gpu["status"].as_str() == Some("free") {
            1
        } else {
            0
        };
        assert_eq!(is_free, 1);
    }

    /// Deserialization test: "busy" status → is_free = 0
    #[test]
    fn test_api_response_busy_gpu() {
        let json = r#"{"data":[{"id":"0","name":"GPU_0","status":"busy"}]}"#;
        #[derive(serde::Deserialize)]
        struct Resp {
            data: Vec<serde_json::Value>,
        }
        let resp: Resp = serde_json::from_str(json).unwrap();
        let gpu = &resp.data[0];
        assert_eq!(gpu["status"], "busy");
        let is_free = if gpu["status"].as_str() == Some("free") {
            1
        } else {
            0
        };
        assert_eq!(is_free, 0);
    }

    /// Verify status field is correctly deserialized from camelCase JSON
    #[test]
    fn test_proto_gpu_info_status_field() {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ProtoGpuInfo {
            #[serde(default)]
            id: String,
            #[serde(default)]
            name: String,
            #[serde(default)]
            status: String,
        }

        #[derive(serde::Deserialize)]
        struct Resp {
            data: Vec<ProtoGpuInfo>,
        }

        // Simulate real API response
        let json = r#"{"data":[
            {"id":"0","name":"GPU_0","status":"free"},
            {"id":"1","name":"GPU_1","status":"busy"},
            {"id":"2","name":"GPU_2","status":"free"}
        ]}"#;

        let resp: Resp = serde_json::from_str(json).unwrap();
        assert_eq!(resp.data.len(), 3);

        let gpus: Vec<GpuInfo> = resp
            .data
            .into_iter()
            .map(|g| {
                let is_free = if g.status == "free" { 1 } else { 0 };
                GpuInfo {
                    id: g.id.parse().unwrap_or(0),
                    name: g.name,
                    is_free,
                }
            })
            .collect();

        assert_eq!(gpus[0].is_free, 1);
        assert_eq!(gpus[1].is_free, 0);
        assert_eq!(gpus[2].is_free, 1);
        assert_eq!(gpus.iter().filter(|g| g.is_free == 1).count(), 2);
    }

    /// Empty status defaults to "" which is NOT "free", so is_free = 0
    #[test]
    fn test_empty_status_means_not_free() {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ProtoGpuInfo {
            #[serde(default)]
            status: String,
        }
        let json = r#"{"status":""}"#;
        let g: ProtoGpuInfo = serde_json::from_str(json).unwrap();
        assert_eq!(g.status, "");
        assert_ne!(g.status, "free");
    }

    /// Missing status field defaults to "" via serde(default)
    #[test]
    fn test_missing_status_defaults_empty() {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ProtoGpuInfo {
            #[serde(default)]
            status: String,
        }
        let json = r#"{"id":"0","name":"GPU_0"}"#;
        let g: ProtoGpuInfo = serde_json::from_str(json).unwrap();
        assert_eq!(g.status, "");
    }

    /// The `--workers` value must reach the RPC `config.extra` map so the
    /// backend creates the job with that worker count. Verifies the shipped
    /// request-builder maps workers (and the other training params) into the
    /// exact extra map the backend reads.
    #[test]
    fn test_build_extra_propagates_workers_and_params() {
        let req = StartTrainRequest {
            model_id: "m_det".into(),
            version_id: "".into(),
            dataset_id: Some("l_2026det".into()),
            target_device: TargetDevice::Zn04,
            net_type: 34, // yolo26n detection
            gpu: "0".into(),
            epochs: Some(100),
            batch_size: Some(64),
            workers: 16,
            origin: 1,
            resume: false,
        };

        let extra = req.build_extra();
        assert_eq!(extra.get("workers").map(|s| s.as_str()), Some("16"));
        assert_eq!(extra.get("epochs").map(|s| s.as_str()), Some("100"));
        assert_eq!(extra.get("batch_size").map(|s| s.as_str()), Some("64"));
        assert_eq!(extra.get("deploymode").map(|s| s.as_str()), Some("100"));
        assert_eq!(extra.get("specificdeploy").map(|s| s.as_str()), Some("103"));
        assert_eq!(extra.get("nettype").map(|s| s.as_str()), Some("34"));
        assert_eq!(
            extra.get("oaldataset").map(|s| s.as_str()),
            Some("l_2026det")
        );
    }

    /// Default workers is 0 when unset (preserves prior behavior).
    #[test]
    fn test_build_extra_default_workers_zero() {
        let req = StartTrainRequest::default();
        let extra = req.build_extra();
        assert_eq!(extra.get("workers").map(|s| s.as_str()), Some("0"));
    }

    /// Each target device resolves to the exact (deploymode, specificdeploy)
    /// pair the backend's convert router dispatches on
    /// (vtmaster_train_backend.convert_model). The 103/1 mix-up shipped as
    /// two raw CLI flags once landed in this order and silently skipped the
    /// ZN04 OTA build, so the pair itself is pinned here.
    #[test]
    fn test_target_device_resolves_deploy_codes() {
        assert_eq!(TargetDevice::Zn04.resolve(), (100, 103));
        assert_eq!(TargetDevice::Zn16.resolve(), (100, 102));
        assert_eq!(TargetDevice::Gpu.resolve(), (200, 1));
        assert_eq!(TargetDevice::Cpu.resolve(), (200, 1));
    }

    /// The resolved codes — not any CLI-level value — are what lands in the
    /// RPC extra map the backend reads.
    #[test]
    fn test_build_extra_target_device_codes() {
        let req = StartTrainRequest {
            model_id: "m_det".into(),
            version_id: "".into(),
            dataset_id: Some("l_2026det".into()),
            target_device: TargetDevice::Zn04,
            net_type: 34,
            gpu: "0".into(),
            epochs: Some(100),
            batch_size: Some(64),
            workers: 16,
            origin: 1,
            resume: false,
        };
        let extra = req.build_extra();
        assert_eq!(extra.get("deploymode").map(|s| s.as_str()), Some("100"));
        assert_eq!(extra.get("specificdeploy").map(|s| s.as_str()), Some("103"));
    }

    /// The canonical TargetDevice enum rides the RPC config as its proto
    /// wire value (UNSPECIFIED=0, ZN16=1, ZN04=2, GPU=3). Newer backends
    /// derive the pair from it; the extra pair is legacy compatibility.
    #[test]
    fn test_target_device_wire_codes() {
        // Mirrors TrainApi::start's mapping; kept in lockstep on purpose.
        let wire = |device: TargetDevice| match device {
            TargetDevice::Zn04 => 2,
            TargetDevice::Zn16 => 1,
            TargetDevice::Gpu | TargetDevice::Cpu => 3,
        };
        assert_eq!(wire(TargetDevice::Zn04), 2);
        assert_eq!(wire(TargetDevice::Zn16), 1);
        assert_eq!(wire(TargetDevice::Gpu), 3);
        assert_eq!(wire(TargetDevice::Cpu), 3);
    }

    /// Classification network mapping: yolo26n-cls nettype 17.
    #[test]
    fn test_build_extra_classification_nettype() {
        let req = StartTrainRequest {
            model_id: "m_cls".into(),
            version_id: "".into(),
            dataset_id: Some("l_2026cls".into()),
            target_device: TargetDevice::Zn04,
            net_type: 17, // yolo26n-cls classification
            gpu: "0".into(),
            epochs: Some(100),
            batch_size: Some(64),
            workers: 16,
            origin: 1,
            resume: false,
        };
        let extra = req.build_extra();
        assert_eq!(extra.get("nettype").map(|s| s.as_str()), Some("17"));
        assert_eq!(extra.get("workers").map(|s| s.as_str()), Some("16"));
    }
}
