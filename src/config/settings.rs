use config::{Config, Environment, File};
use dirs::config_dir;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::error::{Result, VtCliError};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Settings {
    /// VT Server URL (e.g., https://api.vtserver.com)
    pub server: Option<String>,
    /// VT Server token (legacy, prefer api_key)
    pub token: Option<String>,
    /// VT Server API key for authentication
    pub api_key: Option<String>,
    /// Inference Server URL (default: http://localhost:23047)
    pub inference_server: Option<String>,
    /// Inference Server API key (if auth is enabled on inference server)
    pub inference_api_key: Option<String>,
    pub default_user_id: Option<String>,
    /// Cache directory for downloaded models
    pub cache_dir: Option<PathBuf>,
    /// Roboflow API key for model downloads
    pub roboflow_api_key: Option<String>,
    /// Default Roboflow workspace
    pub roboflow_workspace: Option<String>,
    #[serde(default)]
    pub output: OutputConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OutputConfig {
    #[serde(default = "default_format")]
    pub format: String,
    #[serde(default = "default_color")]
    pub color: String,
}

fn default_format() -> String {
    "table".to_string()
}

fn default_color() -> String {
    "auto".to_string()
}

impl Settings {
    pub fn new() -> Result<Self> {
        let config_path = Self::config_path()?;

        let mut builder = Config::builder();

        // Load from config file if exists
        if config_path.exists() {
            builder = builder.add_source(File::from(config_path));
        }

        // Load from environment variables
        builder = builder.add_source(
            Environment::with_prefix("VT")
                .try_parsing(true)
                .separator("_")
                .list_separator(",")
                .with_list_parse_key("gpu_ids"),
        );

        let settings: Settings = builder.build()?.try_deserialize()?;

        Ok(settings)
    }

    pub fn config_path() -> Result<PathBuf> {
        let config_dir = config_dir()
            .ok_or_else(|| VtCliError::Config("Cannot determine config directory".to_string()))?;
        Ok(config_dir.join("vt-cli").join("config.yaml"))
    }

    pub fn get_server(&self) -> Result<String> {
        self.server.clone().ok_or_else(|| {
            VtCliError::Config(
                "Server URL not configured. Please run 'vt-cli auth login' first.".to_string(),
            )
        })
    }

    pub fn get_token(&self) -> Result<String> {
        // Prefer API key if available
        // Check: 1. api_key field, 2. VT_API_KEY env var, 3. token field
        if let Some(ref api_key) = self.api_key {
            return Ok(api_key.clone());
        }
        if let Ok(api_key) = std::env::var("VT_API_KEY") {
            return Ok(api_key);
        }
        self.token
            .clone()
            .ok_or_else(|| VtCliError::NotAuthenticated)
    }

    pub fn clear_token(&mut self) -> Result<()> {
        self.token = None;
        self.api_key = None;
        mutate_config_file(|root| {
            if let Some(m) = root.as_mapping_mut() {
                m.remove(serde_yaml::Value::String("token".into()));
                m.remove(serde_yaml::Value::String("api_key".into()));
            }
        })
    }

    pub fn set_token(&mut self, token: String) -> Result<()> {
        self.token = Some(token.clone());
        mutate_config_file(|root| {
            root["token"] = serde_yaml::Value::String(token);
        })
    }

    pub fn set_api_key(&mut self, api_key: String) -> Result<()> {
        self.api_key = Some(api_key.clone());
        mutate_config_file(|root| {
            root["api_key"] = serde_yaml::Value::String(api_key);
        })
    }

    pub fn get_api_key(&self) -> Option<String> {
        self.api_key
            .clone()
            .or_else(|| std::env::var("VT_API_KEY").ok())
    }

    pub fn has_api_key(&self) -> bool {
        self.api_key.is_some()
    }

    pub fn set_server(&mut self, server: String) -> Result<()> {
        self.server = Some(server.clone());
        mutate_config_file(|root| {
            root["server"] = serde_yaml::Value::String(server);
        })
    }

    pub fn set_inference_server(&mut self, inference_server: String) -> Result<()> {
        self.inference_server = Some(inference_server.clone());
        mutate_config_file(|root| {
            root["inference_server"] = serde_yaml::Value::String(inference_server);
        })
    }

    pub fn get_inference_server(&self) -> Result<String> {
        Ok(std::env::var("VT_INFERENCE_SERVER")
            .ok()
            .or(self.inference_server.clone())
            .unwrap_or_else(|| "http://localhost:23047".to_string()))
    }

    /// Get inference server API key (if authentication is enabled)
    pub fn get_inference_api_key(&self) -> Option<String> {
        self.inference_api_key
            .clone()
            .or_else(|| std::env::var("VIS_API_KEY").ok())
    }

    pub fn set_inference_api_key(&mut self, api_key: String) -> Result<()> {
        self.inference_api_key = Some(api_key.clone());
        mutate_config_file(|root| {
            root["inference_api_key"] = serde_yaml::Value::String(api_key);
        })
    }
}

/// Load the config file as a YAML mapping, apply `edit`, and write it back.
/// Missing/empty files start from an empty mapping. Env-sourced values can
/// never leak because only the file's own content is read and written.
pub(crate) fn mutate_config_file(edit: impl FnOnce(&mut serde_yaml::Value)) -> Result<()> {
    let path = Settings::config_path()?;
    let mut root: serde_yaml::Value = match std::fs::read_to_string(&path) {
        Ok(text) if !text.trim().is_empty() => serde_yaml::from_str(&text)?,
        _ => serde_yaml::Value::Mapping(serde_yaml::Mapping::new()),
    };
    if !root.is_mapping() {
        return Err(VtCliError::Config(format!(
            "config file {} is not a YAML mapping",
            path.display()
        )));
    }
    edit(&mut root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, serde_yaml::to_string(&root)?)?;
    Ok(())
}
