use crate::output::ErrorCode;
use miette::Diagnostic;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, VtCliError>;

#[derive(Debug, Error, Diagnostic)]
pub enum VtCliError {
    #[error("API error: {0}")]
    #[diagnostic(code(vt_cli::api_error))]
    Api(String),

    #[error("Authentication failed: {0}")]
    #[diagnostic(code(vt_cli::auth_error))]
    Auth(String),
    #[error("Operation interrupted by user")]
    #[diagnostic(code(vt_cli::interrupted))]
    Interrupted,

    #[error("Configuration error: {0}")]
    #[diagnostic(code(vt_cli::config_error))]
    Config(String),

    #[error("IO error: {0}")]
    #[diagnostic(code(vt_cli::io_error))]
    Io(#[from] std::io::Error),

    #[error("Network error: {0}")]
    #[diagnostic(code(vt_cli::network_error))]
    Network(#[from] reqwest::Error),

    #[error("Request error: {0}")]
    #[diagnostic(code(vt_cli::request_error))]
    Request(#[from] reqwest_middleware::Error),

    #[error("Serialization error: {0}")]
    #[diagnostic(code(vt_cli::serialization_error))]
    Serialization(#[from] serde_json::Error),

    #[error("Not authenticated. Please run 'vt-cli auth login' first.")]
    #[diagnostic(code(vt_cli::not_authenticated))]
    NotAuthenticated,

    #[error("Resource not found: {0}")]
    #[diagnostic(code(vt_cli::not_found))]
    NotFound(String),

    #[error("Model '{0}' not found on inference server")]
    #[diagnostic(code(vt_cli::model_not_found))]
    ModelNotFound(String),

    #[error("Model '{0}' exists but is not loaded")]
    #[diagnostic(code(vt_cli::model_not_loaded))]
    ModelNotLoaded(String),

    #[error("Inference queue is at capacity, please retry later")]
    #[diagnostic(code(vt_cli::queue_full))]
    QueueFull,

    #[error("Inference timed out")]
    #[diagnostic(code(vt_cli::inference_timeout))]
    InferenceTimeout,

    #[error("Invalid image: {0}")]
    #[diagnostic(code(vt_cli::invalid_image))]
    InvalidImage(String),

    #[error("Invalid input: {0}")]
    #[diagnostic(code(vt_cli::invalid_input))]
    InvalidInput(String),

    #[error("Stream '{0}' not found")]
    #[diagnostic(code(vt_cli::stream_not_found))]
    StreamNotFound(String),

    #[error("Inference server error: {0} (type: {1})")]
    #[diagnostic(code(vt_cli::inference_error))]
    Inference(String, String),

    #[error("Task join error: {0}")]
    #[diagnostic(code(vt_cli::task_join_error))]
    TaskJoin(#[from] tokio::task::JoinError),

    #[error("Zip extraction error: {0}")]
    #[diagnostic(code(vt_cli::zip_error))]
    Zip(String),

    #[error("ConnectRPC error: {0}")]
    #[diagnostic(code(vt_cli::connectrpc_error))]
    ConnectRpc(String),

    #[error("Refused: {0} (pass --yes to proceed in non-interactive mode)")]
    #[diagnostic(code(vt_cli::safety_refusal))]
    SafetyRefusal(String),
}

impl VtCliError {
    /// Get the error code for this error
    pub fn error_code(&self) -> ErrorCode {
        match self {
            Self::NotAuthenticated => ErrorCode::AuthNotAuthenticated,
            Self::Auth(_) => ErrorCode::AuthInvalidCredentials,
            Self::Interrupted => ErrorCode::Unknown,
            Self::ModelNotFound(_) => ErrorCode::ModelNotFound,
            Self::ModelNotLoaded(_) => ErrorCode::ModelNotLoaded,
            Self::QueueFull => ErrorCode::InferenceQueueFull,
            Self::InferenceTimeout => ErrorCode::InferenceTimeout,
            Self::InvalidImage(_) => ErrorCode::InferenceInvalidImage,
            Self::InvalidInput(_) => ErrorCode::ConfigInvalid,
            Self::Inference(_, _) => ErrorCode::InferenceError,
            Self::NotFound(_) => ErrorCode::Unknown,
            Self::StreamNotFound(_) => ErrorCode::Unknown,
            Self::Config(_) => ErrorCode::ConfigInvalid,
            Self::Network(_) => ErrorCode::NetworkError,
            Self::Request(_) => ErrorCode::NetworkError,
            Self::Io(_) => ErrorCode::Unknown,
            Self::Api(_) => ErrorCode::Unknown,
            Self::Serialization(_) => ErrorCode::Unknown,
            Self::TaskJoin(_) => ErrorCode::Unknown,
            Self::Zip(_) => ErrorCode::Unknown,
            Self::ConnectRpc(_) => ErrorCode::NetworkError,
            Self::SafetyRefusal(_) => ErrorCode::Unknown,
        }
    }

    /// Process exit code for scripting (spec §F): 1 general, 2 usage (clap),
    /// 3 auth, 4 network, 5 not found, 6 safety refusal, 7 inference server.
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::NotAuthenticated | Self::Auth(_) => 3,
            Self::Network(_) | Self::Request(_) | Self::ConnectRpc(_) => 4,
            Self::NotFound(_) | Self::ModelNotFound(_) | Self::StreamNotFound(_) => 5,
            Self::SafetyRefusal(_) => 6,
            Self::Inference(_, _)
            | Self::InvalidImage(_)
            | Self::QueueFull
            | Self::InferenceTimeout
            | Self::ModelNotLoaded(_) => 7,
            _ => 1,
        }
    }
}

impl From<config::ConfigError> for VtCliError {
    fn from(e: config::ConfigError) -> Self {
        VtCliError::Config(e.to_string())
    }
}

impl From<serde_yaml::Error> for VtCliError {
    fn from(e: serde_yaml::Error) -> Self {
        VtCliError::Config(format!("YAML serialization error: {}", e))
    }
}

impl From<zip::result::ZipError> for VtCliError {
    fn from(e: zip::result::ZipError) -> Self {
        VtCliError::Zip(e.to_string())
    }
}

impl From<dialoguer::Error> for VtCliError {
    fn from(e: dialoguer::Error) -> Self {
        VtCliError::Io(std::io::Error::other(e.to_string()))
    }
}
