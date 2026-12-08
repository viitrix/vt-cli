//! Model identifier resolver with fuzzy/strict/exact matching

use crate::api::InferenceClient;
use crate::error::{Result, VtCliError};
use crate::generated::ModelInfo;
use colored::Colorize;

/// Match mode for model resolution
#[derive(Debug, Clone, Copy)]
pub enum MatchMode {
    Fuzzy,
    Strict,
    Exact,
}

impl std::fmt::Display for MatchMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MatchMode::Fuzzy => write!(f, "fuzzy"),
            MatchMode::Strict => write!(f, "strict"),
            MatchMode::Exact => write!(f, "exact"),
        }
    }
}

impl std::str::FromStr for MatchMode {
    type Err = VtCliError;

    fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "fuzzy" => Ok(MatchMode::Fuzzy),
            "strict" => Ok(MatchMode::Strict),
            "exact" => Ok(MatchMode::Exact),
            _ => Err(VtCliError::InvalidInput(format!(
                "Invalid match mode '{}'. Use: fuzzy, strict, exact",
                s
            ))),
        }
    }
}

/// Resolved model from identifier
#[derive(Debug, Clone)]
pub struct ResolvedModel {
    pub model_id: String,
    pub model_info: Option<ModelInfo>,
    pub match_mode: MatchMode,
}

/// Model resolver
pub struct ModelResolver {
    client: InferenceClient,
    cached_models: Option<Vec<ModelInfo>>,
}

impl ModelResolver {
    pub fn new(client: InferenceClient) -> Self {
        Self {
            client,
            cached_models: None,
        }
    }

    pub async fn resolve(&mut self, input: &str, mode: MatchMode) -> Result<ResolvedModel> {
        match mode {
            MatchMode::Exact => Ok(ResolvedModel {
                model_id: input.to_string(),
                model_info: None,
                match_mode: MatchMode::Exact,
            }),
            MatchMode::Strict => self.resolve_strict(input).await,
            MatchMode::Fuzzy => self.resolve_fuzzy(input).await,
        }
    }

    async fn resolve_strict(&mut self, input: &str) -> Result<ResolvedModel> {
        let models = self.fetch_models().await?;
        let matched = models.iter().find(|m| m.id == input);

        match matched {
            Some(model) => Ok(ResolvedModel {
                model_id: model.id.clone(),
                model_info: Some(model.clone()),
                match_mode: MatchMode::Strict,
            }),
            None => Err(VtCliError::ModelNotFound(format!(
                "Model '{}' not found. Use 'vt infer model list' to see available models.",
                input
            ))),
        }
    }

    async fn resolve_fuzzy(&mut self, input: &str) -> Result<ResolvedModel> {
        let models = self.fetch_models().await?;

        // Try exact match first
        if let Some(model) = models.iter().find(|m| m.id == input) {
            return Ok(ResolvedModel {
                model_id: model.id.clone(),
                model_info: Some(model.clone()),
                match_mode: MatchMode::Fuzzy,
            });
        }

        // Try substring match
        let input_lower = input.to_lowercase();
        let matched = models
            .iter()
            .find(|m| m.id.to_lowercase().contains(&input_lower));

        match matched {
            Some(model) => {
                eprintln!(
                    "{} Matched model: {} (from input '{}')",
                    "→".green(),
                    model.id.cyan(),
                    input
                );
                Ok(ResolvedModel {
                    model_id: model.id.clone(),
                    model_info: Some(model.clone()),
                    match_mode: MatchMode::Fuzzy,
                })
            }
            None => Err(VtCliError::ModelNotFound(format!(
                "No model matching '{}' found.",
                input
            ))),
        }
    }

    async fn fetch_models(&mut self) -> Result<&[ModelInfo]> {
        if self.cached_models.is_none() {
            let response = self.client.list_models().await?;
            self.cached_models = Some(response.models);
        }
        Ok(self.cached_models.as_ref().unwrap())
    }

    pub fn clear_cache(&mut self) {
        self.cached_models = None;
    }
}
