//! Generated code from build.rs
//!
//! The connectrpc-build generates types in nested module structures:
//! - inference::inference for inference service
//! - vt::service::v1 for VT backend services
//!
//! We re-export commonly used types for easier access.

pub mod inference {
    include!(concat!(env!("OUT_DIR"), "/_connectrpc_inference.rs"));
}

// VT backend service types (ConnectRPC)
// Generated code structure: vt::service::v1::{auth, common, dataset, device, event, labeling, metrics, model, preprocessing, training, upload}
// View types are at: vt::service::v1::__buffa::view::{...View}
#[allow(dead_code)]
pub mod vt {
    include!(concat!(env!("OUT_DIR"), "/_connectrpc_vt.rs"));
}

// Re-export all types from the inner inference module for convenient access
#[allow(unused_imports)]
use inference::inference::*;

// Re-export types that are used by CLI code
pub use inference::inference::{
    AskVideoChunk,
    // Video understanding
    AskVideoRequest,
    AskVideoResponse,
    BboxConstraint,
    BlockInfoResponse,
    BlockInputSpec,
    BlockOutputSpec,
    BoundingBox,
    Classification,
    ClipCompareRequest,
    ClipCompareResponse,
    ClipEmbeddingResponse,
    // Specialized types
    ClipImageRequest,
    ClipTextRequest,
    CountObjective,
    // Eval types
    CreateEvalRequest,
    CreateEvalResponse,
    // Stream types
    CreateStreamRequest,
    // Tuning types
    CreateTuningRequest,
    CreateTuningResponse,
    DeleteEvalJobRequest,
    DeleteEvalJobResponse,
    DeleteStreamRequest,
    DeleteStreamResponse,
    DeleteTuningJobRequest,
    DeleteTuningJobResponse,
    Detection,
    DownloadEvalAllRequest,
    DownloadEvalFileRequest,
    EvalFileChunk,
    EvalJobListResponse,
    EvalJobResponse,
    EvalParams,
    EvalResultResponse,
    // Workflow types
    ExecuteWorkflowRequest,
    ExecuteWorkflowResponse,
    GetEvalJobRequest,
    GetEvalResultRequest,
    GetModelStatusRequest,
    GetStreamRequest,
    GetStreamResultsRequest,
    GetStreamResultsResponse,
    GetTuningJobRequest,
    GetTuningStrategyRequest,
    // Health types
    HealthRequest,
    HealthResponse,
    InferConfig,
    InferFrame,
    // Inference types
    InferRequest,
    InferResponse,
    // Streaming types
    InferStreamRequest,
    InferStreamResponse,
    InferenceResult,
    ListBlocksRequest,
    ListBlocksResponse,
    ListEvalJobsRequest,
    ListModelsRequest,
    ListModelsResponse,
    ListStreamsRequest,
    ListTuningJobsRequest,
    LoadFromUrlRequest,
    // Model
    LoadFromVTServerRequest,
    // Model types
    LoadModelRequest,
    LoadModelResponse,
    MaskData,
    MemoryEntryProto,
    MemoryQueryRequest,
    MemoryQueryResponse,
    ModelConfig,
    ModelInfo,
    ModelSource,
    ModelStatusResponse,
    ModelUrl,
    OcrRequest,
    OcrResponse,
    PointPrompt,
    ReloadModelRequest,
    SamSegmentRequest,
    SamSegmentResponse,
    ScenarioCondition,
    StartStreamRequest,
    StopStreamRequest,
    StreamFrameResult,
    StreamListResponse,
    StreamResponse,
    StreamResult,
    StreamRtsp,
    StreamSourceConfig,
    StreamUrl,
    StreamWebcam,
    Subscribe,
    SubscribeRequest,
    SummarizeVideoRequest,
    SummarizeVideoResponse,
    TextBox,
    ThresholdObjective,
    ThresholdStrategy,
    TuningDataSource,
    TuningJobListResponse,
    TuningJobResponse,
    TuningObjective,
    TuningStrategyResponse,
    TuningStreamConfig,
    UnloadModelRequest,
    UnloadModelResponse,
    Unsubscribe,
    ValidateWorkflowRequest,
    ValidateWorkflowResponse,
    Value,
    ValueList,
    ValueMap,
    WorkflowDefinition,
    WorkflowStep,
    WorkflowValidationError,
};

// Re-export oneof enum modules (these contain the oneof enum variants)
pub use inference::inference::ask_video_request;
pub use inference::inference::memory_query_request;
pub use inference::inference::model_source;
pub use inference::inference::stream_source_config;
pub use inference::inference::subscribe_request;
pub use inference::inference::summarize_video_request;
pub use inference::inference::tuning_data_source;
pub use inference::inference::tuning_objective;
pub use inference::inference::value as value_oneof;
