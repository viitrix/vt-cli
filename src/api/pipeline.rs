//! PipelineService API: the plan object behind "requirement -> plan -> verify".

use serde::{Deserialize, Serialize};

use crate::api::connect_client::{VTClient, PIPELINE_SERVICE};
use crate::api::utils::deserialize_i64_flex;
use crate::error::Result;

/// A plan as the backend reports it.
#[derive(Debug, Clone, Serialize, Deserialize, tabled::Tabled)]
pub struct PlanSummary {
    #[tabled(rename = "PLAN ID")]
    pub plan_id: String,
    #[tabled(rename = "STATUS")]
    pub status: String,
    #[tabled(rename = "REQUIREMENT")]
    pub requirement: String,
    #[tabled(rename = "STAGES")]
    pub stage_progress: String,
    #[tabled(rename = "STALE")]
    pub stale: bool,
}

/// One stage of a plan, as the backend reports it.
///
/// The wire shape is camelCase and the stored shape is snake_case: the
/// container-level `rename_all` applies to deserialization only, so the
/// `--output json` document `pipeline get` prints uses the same field names as
/// the rest of the CLI's output.
///
/// The `i64` timestamps go through `deserialize_i64_flex` because proto3 JSON
/// encodes int64 as a *string* (`"startedAt":"1789269298"`), which plain
/// deserialization rejects. The backend omits zero-valued fields, so
/// `default` stays: a still-running stage has no `finishedAt` at all.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all(deserialize = "camelCase"))]
pub struct PlanStage {
    #[serde(default)]
    pub stage_id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub params_json: String,
    #[serde(default)]
    pub artifacts_json: String,
    #[serde(default)]
    pub gate_json: String,
    #[serde(default)]
    pub gate_result_json: String,
    #[serde(default)]
    pub actual_command: String,
    #[serde(default)]
    pub audit_json: String,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub owner: String,
    #[serde(default, deserialize_with = "deserialize_i64_flex")]
    pub started_at: i64,
    #[serde(default, deserialize_with = "deserialize_i64_flex")]
    pub finished_at: i64,
}

/// A whole plan, as the backend reports it.
///
/// `get` returns this (not `PlanSummary`) so the stage locks, owners, errors
/// and `actual_command` audit trail the platform tells operators to inspect
/// are actually readable from the CLI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all(deserialize = "camelCase"))]
pub struct Plan {
    #[serde(default)]
    pub plan_id: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub requirement: String,
    #[serde(default)]
    pub source_json: String,
    #[serde(default)]
    pub intent_json: String,
    #[serde(default)]
    pub probe_json: String,
    #[serde(default)]
    pub reuse_json: String,
    #[serde(default)]
    pub targets_json: String,
    #[serde(default)]
    pub stages: Vec<PlanStage>,
    #[serde(default)]
    pub approved_by: String,
    #[serde(default, deserialize_with = "deserialize_i64_flex")]
    pub approved_at: i64,
    #[serde(default, deserialize_with = "deserialize_i64_flex")]
    pub last_heartbeat: i64,
    #[serde(default)]
    pub stale: bool,
    #[serde(default, deserialize_with = "deserialize_i64_flex")]
    pub created_at: i64,
    #[serde(default, deserialize_with = "deserialize_i64_flex")]
    pub updated_at: i64,
}

impl Plan {
    /// The compact overview (`list`, and the `get` table header).
    pub fn summary(&self) -> PlanSummary {
        let done = self
            .stages
            .iter()
            .filter(|s| s.status == "done" || s.status == "skipped")
            .count();
        PlanSummary {
            plan_id: self.plan_id.clone(),
            status: self.status.clone(),
            requirement: self.requirement.clone(),
            stage_progress: format!("{}/{}", done, self.stages.len()),
            stale: self.stale,
        }
    }
}

#[derive(Debug, Deserialize)]
struct ConnectPlanResponse {
    data: Option<Plan>,
}

#[derive(Debug, Deserialize)]
struct ConnectPlanListResponse {
    #[serde(default)]
    data: Vec<Plan>,
    pagination: Option<ConnectPagination>,
}

#[derive(Debug, Deserialize)]
struct ConnectPagination {
    #[serde(default)]
    total: i32,
}

#[derive(Debug, Deserialize)]
struct ConnectCreatePlanResponse {
    #[serde(rename = "planId", default)]
    plan_id: String,
}

#[derive(Debug, Deserialize)]
struct ConnectStageResponse {
    data: Option<PlanStage>,
    #[serde(rename = "stageSecretsJson", default)]
    stage_secrets_json: Option<String>,
}

/// Result of `stage-start`: the stage's new status plus any stage-scoped
/// secrets the platform released for this execution.
#[derive(Debug)]
pub struct StageStartOutcome {
    pub status: String,
    /// A JSON object (e.g. `{"device_password": "..."}`), or empty.
    pub secrets_json: String,
}

/// Operations on vt.service.v1.PipelineService.
pub struct PipelineApi;

impl PipelineApi {
    #[allow(clippy::too_many_arguments)]
    pub async fn create(
        client: &VTClient,
        requirement: &str,
        source_json: &str,
        intent_json: &str,
        probe_json: &str,
        reuse_json: &str,
        targets_json: &str,
        stages_json: &str,
    ) -> Result<String> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct CreatePlanRpcRequest<'a> {
            requirement: &'a str,
            source_json: &'a str,
            intent_json: &'a str,
            probe_json: &'a str,
            reuse_json: &'a str,
            targets_json: &'a str,
            stages_json: &'a str,
        }

        let resp: ConnectCreatePlanResponse = client
            .unary_call(
                PIPELINE_SERVICE,
                "CreatePlan",
                &CreatePlanRpcRequest {
                    requirement,
                    source_json,
                    intent_json,
                    probe_json,
                    reuse_json,
                    targets_json,
                    stages_json,
                },
            )
            .await?;
        Ok(resp.plan_id)
    }

    pub async fn get(client: &VTClient, plan_id: &str) -> Result<Plan> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct GetPlanRpcRequest<'a> {
            plan_id: &'a str,
        }

        let resp: ConnectPlanResponse = client
            .unary_call(PIPELINE_SERVICE, "GetPlan", &GetPlanRpcRequest { plan_id })
            .await?;
        resp.data.ok_or_else(|| {
            crate::error::VtCliError::NotFound(format!("Plan not found: {plan_id}"))
        })
    }

    pub async fn list(
        client: &VTClient,
        status: Option<&str>,
        page: i32,
        page_size: i32,
    ) -> Result<(Vec<PlanSummary>, i32)> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct ListPlansRpcRequest<'a> {
            page: i32,
            page_size: i32,
            #[serde(skip_serializing_if = "Option::is_none")]
            status: Option<&'a str>,
        }

        let resp: ConnectPlanListResponse = client
            .unary_call(
                PIPELINE_SERVICE,
                "ListPlans",
                &ListPlansRpcRequest { page, page_size, status },
            )
            .await?;
        let total = resp.pagination.map(|p| p.total).unwrap_or(0);
        // `list` stays a compact overview; only `get` returns the whole plan.
        Ok((resp.data.iter().map(Plan::summary).collect(), total))
    }

    pub async fn approve(client: &VTClient, plan_id: &str) -> Result<()> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct ApprovePlanRpcRequest<'a> {
            plan_id: &'a str,
        }

        let _: serde_json::Value = client
            .unary_call(
                PIPELINE_SERVICE,
                "ApprovePlan",
                &ApprovePlanRpcRequest { plan_id },
            )
            .await?;
        Ok(())
    }

    pub async fn start_stage(
        client: &VTClient,
        plan_id: &str,
        stage_id: &str,
        owner: Option<&str>,
        force: bool,
    ) -> Result<StageStartOutcome> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct StartStageRpcRequest<'a> {
            plan_id: &'a str,
            stage_id: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            owner: Option<&'a str>,
            force: bool,
        }

        let resp: ConnectStageResponse = client
            .unary_call(
                PIPELINE_SERVICE,
                "StartStage",
                &StartStageRpcRequest {
                    plan_id,
                    stage_id,
                    owner,
                    force,
                },
            )
            .await?;
        Ok(StageStartOutcome {
            status: resp.data.map(|s| s.status).unwrap_or_default(),
            secrets_json: resp.stage_secrets_json.unwrap_or_default(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn finish_stage(
        client: &VTClient,
        plan_id: &str,
        stage_id: &str,
        status: &str,
        artifacts_json: Option<&str>,
        actual_command: Option<&str>,
        audit_json: Option<&str>,
        gate_result_json: Option<&str>,
        error: Option<&str>,
    ) -> Result<String> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct FinishStageRpcRequest<'a> {
            plan_id: &'a str,
            stage_id: &'a str,
            status: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            artifacts_json: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            actual_command: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            audit_json: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            gate_result_json: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            error: Option<&'a str>,
        }

        let resp: ConnectStageResponse = client
            .unary_call(
                PIPELINE_SERVICE,
                "FinishStage",
                &FinishStageRpcRequest {
                    plan_id,
                    stage_id,
                    status,
                    artifacts_json,
                    actual_command,
                    audit_json,
                    gate_result_json,
                    error,
                },
            )
            .await?;
        Ok(resp.data.map(|s| s.status).unwrap_or_default())
    }

    pub async fn heartbeat(client: &VTClient, plan_id: &str) -> Result<()> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct HeartbeatRpcRequest<'a> {
            plan_id: &'a str,
        }

        let _: serde_json::Value = client
            .unary_call(
                PIPELINE_SERVICE,
                "Heartbeat",
                &HeartbeatRpcRequest { plan_id },
            )
            .await?;
        Ok(())
    }
}
