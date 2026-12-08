//! ConnectRPC client for inference server

use std::path::Path;

use crate::error::{Result, VtCliError};
use crate::generated::{
    AskVideoChunk, AskVideoRequest, AskVideoResponse, MemoryQueryRequest, MemoryQueryResponse,
    SummarizeVideoRequest, SummarizeVideoResponse,
};
use reqwest::Client as ReqwestClient;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
struct ConnectRpcError {
    code: String,
    message: String,
}

fn map_error(error: ConnectRpcError) -> VtCliError {
    // Parse structured error_type from message prefix: [error_type] message
    let (error_type, message) = if let Some(rest) = error.message.strip_prefix('[') {
        if let Some((et, msg)) = rest.split_once("] ") {
            (Some(et.to_string()), msg.to_string())
        } else {
            (None, error.message.clone())
        }
    } else {
        (None, error.message.clone())
    };

    if let Some(et) = error_type {
        return match et.as_str() {
            "stream_not_found" | "stream_connection_failed" | "frame_decode_error" => {
                VtCliError::StreamNotFound(message)
            }
            "model_not_found" => VtCliError::ModelNotFound(message),
            "model_not_loaded" => VtCliError::ModelNotLoaded(message),
            "queue_full" | "max_streams_reached" => VtCliError::QueueFull,
            "invalid_request" | "invalid_image" => VtCliError::InvalidInput(message),
            _ => VtCliError::Inference(message, error.code),
        };
    }

    // Fallback to code-based matching for unstructured errors
    match error.code.as_str() {
        "not_found" => VtCliError::NotFound(message),
        "unavailable" => VtCliError::ModelNotLoaded(message),
        "resource_exhausted" => VtCliError::QueueFull,
        "deadline_exceeded" => VtCliError::InferenceTimeout,
        "invalid_argument" => VtCliError::InvalidInput(message),
        _ => VtCliError::Inference(message, error.code),
    }
}

#[derive(Clone)]
pub struct InferenceClient {
    pub(crate) base_url: String,
    pub(crate) http: ReqwestClient,
    pub(crate) token: Option<String>,
}

impl InferenceClient {
    pub fn new(base_url: &str, token: Option<&str>) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            http: ReqwestClient::new(),
            token: token.map(|t| t.to_string()),
        }
    }

    async fn call<T: Serialize, R: DeserializeOwned>(
        &self,
        service: &str,
        method: &str,
        request: &T,
    ) -> Result<R> {
        let url = format!("{}/inference.{}/{}", self.base_url, service, method);
        let mut req = self
            .http
            .post(&url)
            .header("Content-Type", "application/json")
            .json(request);
        if let Some(ref token) = self.token {
            req = req.bearer_auth(token);
        }

        let response = req.send().await?;
        if !response.status().is_success() {
            let text = response.text().await?;
            let err: ConnectRpcError =
                serde_json::from_str(&text).map_err(|_| VtCliError::Api(text))?;
            return Err(map_error(err));
        }
        Ok(response.json().await?)
    }

    // Inference
    pub async fn infer(
        &self,
        request: &crate::generated::InferRequest,
    ) -> Result<crate::generated::InferResponse> {
        self.call("InferenceService", "Infer", request).await
    }

    // Model
    pub async fn list_models(&self) -> Result<crate::generated::ListModelsResponse> {
        self.call("ModelService", "ListModels", &serde_json::json!({}))
            .await
    }

    pub async fn load_model(
        &self,
        request: &crate::generated::LoadModelRequest,
    ) -> Result<crate::generated::LoadModelResponse> {
        self.call("ModelService", "LoadModel", request).await
    }

    pub async fn load_model_from_url(
        &self,
        req: &crate::generated::LoadFromUrlRequest,
    ) -> Result<crate::generated::LoadModelResponse> {
        self.call("ModelService", "LoadModelFromUrl", req).await
    }

    pub async fn load_from_vt_server(
        &self,
        req: &crate::generated::LoadFromVTServerRequest,
    ) -> Result<crate::generated::LoadModelResponse> {
        self.call("ModelService", "LoadFromVTServer", req).await
    }

    pub async fn unload_model(
        &self,
        model_id: &str,
    ) -> Result<crate::generated::UnloadModelResponse> {
        self.call(
            "ModelService",
            "UnloadModel",
            &serde_json::json!({"modelId": model_id}),
        )
        .await
    }

    pub async fn reload_model(
        &self,
        model_id: &str,
    ) -> Result<crate::generated::LoadModelResponse> {
        self.call(
            "ModelService",
            "ReloadModel",
            &serde_json::json!({"modelId": model_id}),
        )
        .await
    }

    pub async fn get_model_status(
        &self,
        model_id: &str,
    ) -> Result<crate::generated::ModelStatusResponse> {
        self.call(
            "ModelService",
            "GetModelStatus",
            &serde_json::json!({"modelId": model_id}),
        )
        .await
    }

    // Health
    pub async fn health(&self) -> Result<crate::generated::HealthResponse> {
        self.call("HealthService", "Health", &serde_json::json!({}))
            .await
    }

    // Stream
    pub async fn create_stream(
        &self,
        request: &crate::generated::CreateStreamRequest,
    ) -> Result<crate::generated::StreamResponse> {
        self.call("StreamService", "CreateStream", request).await
    }

    pub async fn list_streams(&self) -> Result<crate::generated::StreamListResponse> {
        self.call("StreamService", "ListStreams", &serde_json::json!({}))
            .await
    }

    pub async fn delete_stream(
        &self,
        stream_id: &str,
    ) -> Result<crate::generated::DeleteStreamResponse> {
        self.call(
            "StreamService",
            "DeleteStream",
            &serde_json::json!({"streamId": stream_id}),
        )
        .await
    }

    pub async fn get_stream(&self, stream_id: &str) -> Result<crate::generated::StreamResponse> {
        self.call(
            "StreamService",
            "GetStream",
            &serde_json::json!({"streamId": stream_id}),
        )
        .await
    }

    // Eval
    pub async fn create_eval_job(
        &self,
        request: &crate::generated::CreateEvalRequest,
    ) -> Result<crate::generated::CreateEvalResponse> {
        self.call("EvalService", "CreateEvalJob", request).await
    }

    pub async fn list_eval_jobs(&self) -> Result<crate::generated::EvalJobListResponse> {
        self.call("EvalService", "ListEvalJobs", &serde_json::json!({}))
            .await
    }

    pub async fn get_eval_job(&self, job_id: &str) -> Result<crate::generated::EvalJobResponse> {
        self.call(
            "EvalService",
            "GetEvalJob",
            &serde_json::json!({"jobId": job_id}),
        )
        .await
    }

    pub async fn get_eval_result(
        &self,
        job_id: &str,
    ) -> Result<crate::generated::EvalResultResponse> {
        self.call(
            "EvalService",
            "GetEvalResult",
            &serde_json::json!({"jobId": job_id}),
        )
        .await
    }

    pub async fn delete_eval_job(
        &self,
        job_id: &str,
    ) -> Result<crate::generated::DeleteEvalJobResponse> {
        self.call(
            "EvalService",
            "DeleteEvalJob",
            &serde_json::json!({"jobId": job_id}),
        )
        .await
    }

    pub async fn download_eval_file(
        &self,
        req: &crate::generated::DownloadEvalFileRequest,
        out: &Path,
    ) -> Result<()> {
        let mut buf: Vec<u8> = Vec::new();
        let mut stream = self
            .eval_client()?
            .download_eval_file(req.clone())
            .await
            .map_err(|e| VtCliError::Api(format!("download_eval_file failed: {}", e)))?;
        while let Some(msg) = stream
            .message::<crate::generated::EvalFileChunk>()
            .await
            .map_err(|e| VtCliError::Api(format!("download_eval_file stream failed: {}", e)))?
        {
            let chunk = msg.to_owned_message();
            buf.extend_from_slice(&chunk.data);
        }
        tokio::fs::write(out, buf).await?;
        Ok(())
    }

    pub async fn download_eval_all(
        &self,
        req: &crate::generated::DownloadEvalAllRequest,
        dir: &Path,
    ) -> Result<()> {
        let mut files: std::collections::HashMap<String, Vec<u8>> =
            std::collections::HashMap::new();
        let mut stream = self
            .eval_client()?
            .download_eval_all(req.clone())
            .await
            .map_err(|e| VtCliError::Api(format!("download_eval_all failed: {}", e)))?;
        while let Some(msg) = stream
            .message::<crate::generated::EvalFileChunk>()
            .await
            .map_err(|e| VtCliError::Api(format!("download_eval_all stream failed: {}", e)))?
        {
            let chunk = msg.to_owned_message();
            files
                .entry(chunk.file_name.clone())
                .or_default()
                .extend_from_slice(&chunk.data);
        }
        for (name, bytes) in &files {
            tokio::fs::write(dir.join(name), bytes).await?;
        }
        Ok(())
    }

    // Tuning
    pub async fn create_tuning_job(
        &self,
        request: &crate::generated::CreateTuningRequest,
    ) -> Result<crate::generated::CreateTuningResponse> {
        self.call("TuningService", "CreateTuningJob", request).await
    }

    pub async fn list_tuning_jobs(&self) -> Result<crate::generated::TuningJobListResponse> {
        self.call("TuningService", "ListTuningJobs", &serde_json::json!({}))
            .await
    }

    pub async fn get_tuning_job(
        &self,
        job_id: &str,
    ) -> Result<crate::generated::TuningJobResponse> {
        self.call(
            "TuningService",
            "GetTuningJob",
            &serde_json::json!({"jobId": job_id}),
        )
        .await
    }

    pub async fn delete_tuning_job(
        &self,
        job_id: &str,
    ) -> Result<crate::generated::DeleteTuningJobResponse> {
        self.call(
            "TuningService",
            "DeleteTuningJob",
            &serde_json::json!({"jobId": job_id}),
        )
        .await
    }

    pub async fn get_tuning_strategy(
        &self,
        job_id: &str,
    ) -> Result<crate::generated::TuningStrategyResponse> {
        self.call(
            "TuningService",
            "GetTuningStrategy",
            &serde_json::json!({"jobId": job_id}),
        )
        .await
    }

    // Stream control
    pub async fn start_stream(&self, stream_id: &str) -> Result<crate::generated::StreamResponse> {
        self.call(
            "StreamService",
            "StartStream",
            &serde_json::json!({"streamId": stream_id}),
        )
        .await
    }

    pub async fn stop_stream(&self, stream_id: &str) -> Result<crate::generated::StreamResponse> {
        self.call(
            "StreamService",
            "StopStream",
            &serde_json::json!({"streamId": stream_id}),
        )
        .await
    }

    pub async fn get_stream_results(
        &self,
        stream_id: &str,
        limit: Option<u32>,
    ) -> Result<crate::generated::GetStreamResultsResponse> {
        let mut req = serde_json::json!({"streamId": stream_id});
        if let Some(n) = limit {
            req["limit"] = serde_json::json!(n);
        }
        self.call("StreamService", "GetStreamResults", &req).await
    }

    // Workflow
    pub async fn execute_workflow(
        &self,
        request: &crate::generated::ExecuteWorkflowRequest,
    ) -> Result<crate::generated::ExecuteWorkflowResponse> {
        self.call("WorkflowService", "ExecuteWorkflow", request)
            .await
    }

    pub async fn validate_workflow(
        &self,
        request: &crate::generated::ValidateWorkflowRequest,
    ) -> Result<crate::generated::ValidateWorkflowResponse> {
        self.call("WorkflowService", "ValidateWorkflow", request)
            .await
    }

    pub async fn list_blocks(&self) -> Result<crate::generated::ListBlocksResponse> {
        self.call("WorkflowService", "ListBlocks", &serde_json::json!({}))
            .await
    }

    // CLIP
    pub async fn clip_embed_image(
        &self,
        req: &crate::generated::ClipImageRequest,
    ) -> Result<crate::generated::ClipEmbeddingResponse> {
        self.call("SpecializedService", "ClipEmbedImage", req).await
    }

    pub async fn clip_embed_text(
        &self,
        req: &crate::generated::ClipTextRequest,
    ) -> Result<crate::generated::ClipEmbeddingResponse> {
        self.call("SpecializedService", "ClipEmbedText", req).await
    }

    pub async fn clip_compare(
        &self,
        req: &crate::generated::ClipCompareRequest,
    ) -> Result<crate::generated::ClipCompareResponse> {
        self.call("SpecializedService", "ClipCompare", req).await
    }

    // SAM
    pub async fn sam_segment(
        &self,
        req: &crate::generated::SamSegmentRequest,
    ) -> Result<crate::generated::SamSegmentResponse> {
        self.call("SpecializedService", "SamSegment", req).await
    }

    // OCR
    pub async fn ocr_recognize(
        &self,
        req: &crate::generated::OcrRequest,
    ) -> Result<crate::generated::OcrResponse> {
        self.call("SpecializedService", "OcrRecognize", req).await
    }

    // Video understanding
    pub async fn ask_video(&self, req: &AskVideoRequest) -> Result<AskVideoResponse> {
        self.call("VideoUnderstandingService", "AskVideo", req)
            .await
    }
    pub async fn ask_video_stream(
        &self,
        req: &AskVideoRequest,
        mut on_delta: impl FnMut(String) -> Result<()>,
    ) -> Result<()> {
        let mut stream = self
            .video_client()?
            .ask_video_stream(req.clone())
            .await
            .map_err(|e| VtCliError::Api(format!("ask_video_stream failed: {}", e)))?;
        while let Some(msg) = stream
            .message::<AskVideoChunk>()
            .await
            .map_err(|e| VtCliError::Api(format!("ask_video_stream stream failed: {}", e)))?
        {
            let chunk = msg.to_owned_message();
            on_delta(chunk.text_delta)?;
        }
        Ok(())
    }
    pub async fn summarize_video(
        &self,
        req: &SummarizeVideoRequest,
    ) -> Result<SummarizeVideoResponse> {
        self.call("VideoUnderstandingService", "SummarizeVideo", req)
            .await
    }
    pub async fn query_memory(&self, req: &MemoryQueryRequest) -> Result<MemoryQueryResponse> {
        self.call("VideoUnderstandingService", "QueryMemory", req)
            .await
    }
}

#[cfg(test)]
mod tests {
    use crate::generated::{
        AskVideoRequest, ClipTextRequest, LoadFromUrlRequest, OcrRequest, PointPrompt,
        SamSegmentRequest,
    };

    #[tokio::test]
    async fn load_from_url_builds_correct_path() {
        // Verify the request serializes with camelCase field names.
        let body = serde_json::to_value(LoadFromUrlRequest {
            url: "https://x/model.onnx".into(),
            model_id: Some("m1".into()),
            checksum: None,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(body["url"], "https://x/model.onnx");
        assert_eq!(body["modelId"], "m1");
    }

    #[tokio::test]
    async fn clip_request_serializes_camel_case() {
        let body = serde_json::to_value(ClipTextRequest {
            text: "a dog".into(),
            model_id: Some("clip".into()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(body["modelId"], "clip");
    }

    #[tokio::test]
    async fn sam_request_serializes_points() {
        let body = serde_json::to_value(SamSegmentRequest {
            image_data: vec![1, 2, 3],
            points: vec![PointPrompt {
                x: 1.0,
                y: 2.0,
                label: 1,
                ..Default::default()
            }],
            boxes: Vec::new(),
            model_id: Some("sam".into()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(body["imageData"], "AQID"); // bytes → base64 (proto3 JSON), NOT a JSON array
        assert_eq!(body["modelId"], "sam");
        assert_eq!(body["points"][0]["x"], 1.0);
        assert_eq!(body["points"][0]["y"], 2.0);
        assert_eq!(body["points"][0]["label"], 1);
    }

    #[tokio::test]
    async fn ocr_request_serializes_languages() {
        let body = serde_json::to_value(OcrRequest {
            image_data: vec![9],
            languages: vec!["en".into()],
            model_id: None,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(body["languages"][0], "en");
    }

    #[tokio::test]
    async fn video_request_serializes_source() {
        let body = serde_json::to_value(AskVideoRequest {
            source: Some(crate::generated::ask_video_request::Source::VideoPath(
                "v.mp4".into(),
            )),
            prompt: "hi".into(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(body["prompt"], "hi");
    }
}
