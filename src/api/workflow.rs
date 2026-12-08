//! Workflow API (simplified)

use crate::api::InferenceClient;
use crate::error::Result;
use crate::generated::*;

pub struct WorkflowApi;

impl WorkflowApi {
    pub async fn execute(
        client: &InferenceClient,
        request: &ExecuteWorkflowRequest,
    ) -> Result<ExecuteWorkflowResponse> {
        client.execute_workflow(request).await
    }

    pub async fn validate(
        client: &InferenceClient,
        request: &ValidateWorkflowRequest,
    ) -> Result<ValidateWorkflowResponse> {
        client.validate_workflow(request).await
    }

    pub async fn list_blocks(client: &InferenceClient) -> Result<ListBlocksResponse> {
        client.list_blocks().await
    }
}
