//! Stream API (simplified)

use crate::api::InferenceClient;
use crate::error::Result;
use crate::generated::*;

pub struct StreamApi;

impl StreamApi {
    pub async fn create(
        client: &InferenceClient,
        request: &CreateStreamRequest,
    ) -> Result<StreamResponse> {
        client.create_stream(request).await
    }

    pub async fn list(client: &InferenceClient) -> Result<StreamListResponse> {
        client.list_streams().await
    }

    pub async fn delete(client: &InferenceClient, stream_id: &str) -> Result<DeleteStreamResponse> {
        client.delete_stream(stream_id).await
    }

    pub async fn start(client: &InferenceClient, stream_id: &str) -> Result<StreamResponse> {
        client.start_stream(stream_id).await
    }

    pub async fn stop(client: &InferenceClient, stream_id: &str) -> Result<StreamResponse> {
        client.stop_stream(stream_id).await
    }
}
