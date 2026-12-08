use chrono::{DateTime, Utc};
use serde::{Serialize, Serializer};
use serde_json::Value;

/// Unified response wrapper for all CLI commands.
/// Provides consistent structure for AI agent consumption.
#[derive(Debug, Serialize)]
pub struct CommandResponse<T> {
    /// Whether the command succeeded
    pub success: bool,
    /// Response data (present on success)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    /// Error details (present on failure)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorDetail>,
    /// Response metadata
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<ResponseMeta>,
}

impl<T: Serialize> CommandResponse<T> {
    /// Create a successful response with data
    pub fn success(data: T) -> Self {
        Self {
            success: true,
            data: Some(data),
            error: None,
            meta: None,
        }
    }

    /// Create a successful response with data and metadata
    pub fn success_with_meta(data: T, meta: ResponseMeta) -> Self {
        Self {
            success: true,
            data: Some(data),
            error: None,
            meta: Some(meta),
        }
    }

    /// Create an error response
    pub fn error(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            success: false,
            data: None,
            error: Some(ErrorDetail {
                code: code.to_string(),
                message: message.into(),
                details: None,
            }),
            meta: None,
        }
    }

    /// Create an error response with additional details
    pub fn error_with_details(code: ErrorCode, message: impl Into<String>, details: Value) -> Self {
        Self {
            success: false,
            data: None,
            error: Some(ErrorDetail {
                code: code.to_string(),
                message: message.into(),
                details: Some(details),
            }),
            meta: None,
        }
    }
}

/// Error details for structured error responses
#[derive(Debug, Serialize)]
pub struct ErrorDetail {
    /// Machine-readable error code
    pub code: String,
    /// Human-readable error message
    pub message: String,
    /// Additional error context
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

/// Response metadata for additional context
#[derive(Debug, Default, Serialize)]
pub struct ResponseMeta {
    /// Job ID for async operations
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    /// Total count for paginated results
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    /// Current page for paginated results
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// Page size for paginated results
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// Response timestamp
    pub timestamp: DateTime<Utc>,
}

impl ResponseMeta {
    pub fn new() -> Self {
        Self {
            timestamp: Utc::now(),
            ..Default::default()
        }
    }

    pub fn job_id(mut self, job_id: impl Into<String>) -> Self {
        self.job_id = Some(job_id.into());
        self
    }

    pub fn pagination(mut self, total: u64, page: u32, page_size: u32) -> Self {
        self.total = Some(total);
        self.page = Some(page);
        self.page_size = Some(page_size);
        self
    }
}

/// Machine-readable error codes for programmatic handling
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    // Authentication errors (AUTH_xxx)
    AuthNotAuthenticated,
    AuthTokenExpired,
    AuthInvalidCredentials,
    AuthPermissionDenied,

    // Model errors (MODEL_xxx)
    ModelNotFound,
    ModelNotLoaded,
    ModelAlreadyExists,
    ModelLoadFailed,
    ModelInvalid,

    // Dataset errors (DATASET_xxx)
    DatasetNotFound,
    DatasetUploadFailed,
    DatasetInvalid,

    // Training errors (TRAIN_xxx)
    TrainJobFailed,
    TrainNoGpusAvailable,
    TrainJobNotFound,
    TrainInvalidParams,

    // Inference errors (INFER_xxx)
    InferenceTimeout,
    InferenceInvalidImage,
    InferenceQueueFull,
    InferenceError,

    // Evaluation errors (EVAL_xxx)
    EvalFailed,
    EvalJobNotFound,
    EvalDatasetNotFound,

    // Tuning errors (TUNE_xxx)
    TuneFailed,
    TuneJobNotFound,
    TuneInvalidParams,

    // Stream errors (STREAM_xxx)
    StreamNotFound,
    StreamCreateFailed,
    StreamStartFailed,

    // Workflow errors (WORKFLOW_xxx)
    WorkflowValidationFailed,
    WorkflowExecutionFailed,

    // Configuration errors (CONFIG_xxx)
    ConfigNotFound,
    ConfigInvalid,

    // Network errors (NETWORK_xxx)
    NetworkError,
    NetworkTimeout,

    // Generic errors
    Unknown,
}

impl ErrorCode {
    /// Get the string representation of the error code
    pub fn as_str(&self) -> &'static str {
        match self {
            // Authentication
            Self::AuthNotAuthenticated => "AUTH_001",
            Self::AuthTokenExpired => "AUTH_002",
            Self::AuthInvalidCredentials => "AUTH_003",
            Self::AuthPermissionDenied => "AUTH_004",

            // Model
            Self::ModelNotFound => "MODEL_001",
            Self::ModelNotLoaded => "MODEL_002",
            Self::ModelAlreadyExists => "MODEL_003",
            Self::ModelLoadFailed => "MODEL_004",
            Self::ModelInvalid => "MODEL_005",

            // Dataset
            Self::DatasetNotFound => "DATASET_001",
            Self::DatasetUploadFailed => "DATASET_002",
            Self::DatasetInvalid => "DATASET_003",

            // Training
            Self::TrainJobFailed => "TRAIN_001",
            Self::TrainNoGpusAvailable => "TRAIN_002",
            Self::TrainJobNotFound => "TRAIN_003",
            Self::TrainInvalidParams => "TRAIN_004",

            // Inference
            Self::InferenceTimeout => "INFER_001",
            Self::InferenceInvalidImage => "INFER_002",
            Self::InferenceQueueFull => "INFER_003",
            Self::InferenceError => "INFER_004",

            // Evaluation
            Self::EvalFailed => "EVAL_001",
            Self::EvalJobNotFound => "EVAL_002",
            Self::EvalDatasetNotFound => "EVAL_003",

            // Tuning
            Self::TuneFailed => "TUNE_001",
            Self::TuneJobNotFound => "TUNE_002",
            Self::TuneInvalidParams => "TUNE_003",

            // Stream
            Self::StreamNotFound => "STREAM_001",
            Self::StreamCreateFailed => "STREAM_002",
            Self::StreamStartFailed => "STREAM_003",

            // Workflow
            Self::WorkflowValidationFailed => "WORKFLOW_001",
            Self::WorkflowExecutionFailed => "WORKFLOW_002",

            // Config
            Self::ConfigNotFound => "CONFIG_001",
            Self::ConfigInvalid => "CONFIG_002",

            // Network
            Self::NetworkError => "NETWORK_001",
            Self::NetworkTimeout => "NETWORK_002",

            // Generic
            Self::Unknown => "UNKNOWN",
        }
    }
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl Serialize for ErrorCode {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_success_response() {
        let response: CommandResponse<String> = CommandResponse::success("test data".to_string());
        assert!(response.success);
        assert_eq!(response.data, Some("test data".to_string()));
        assert!(response.error.is_none());
    }

    #[test]
    fn test_error_response() {
        let response: CommandResponse<()> =
            CommandResponse::error(ErrorCode::ModelNotFound, "Model not found: model-123");
        assert!(!response.success);
        assert!(response.data.is_none());
        assert!(response.error.is_some());
        let error = response.error.unwrap();
        assert_eq!(error.code, "MODEL_001");
        assert_eq!(error.message, "Model not found: model-123");
    }

    #[test]
    fn test_error_code_serialization() {
        let code = ErrorCode::TrainJobFailed;
        let json = serde_json::to_string(&code).unwrap();
        assert_eq!(json, "\"TRAIN_001\"");
    }
}
