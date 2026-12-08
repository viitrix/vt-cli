//! Model caching for downloaded models.
//!
//! Models downloaded from VT Server or Roboflow are cached locally
//! with 7-day TTL to avoid repeated downloads.
//!
//! Cache directory priority:
//! 1. VT_INFER_CACHE_DIR environment variable
//! 2. VT_CACHE_DIR environment variable (legacy)
//! 3. cache_dir from config file
//! 4. ~/.cache/vt-infer (default)

use dirs::cache_dir;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::config::Settings;
use crate::error::{Result, VtCliError};

/// Cache TTL in seconds (7 days)
const CACHE_TTL_SECS: u64 = 7 * 24 * 60 * 60;

/// Environment variable for unified cache directory (priority 1)
const VT_INFER_CACHE_DIR_ENV: &str = "VT_INFER_CACHE_DIR";

/// Legacy environment variable for cache directory (priority 2)
const VT_CACHE_DIR_ENV: &str = "VT_CACHE_DIR";

/// Default cache directory name
const DEFAULT_CACHE_DIR_NAME: &str = "vt-infer";

/// Cached model metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedModel {
    /// Model ID used on inference server
    pub model_id: String,
    /// Source backend
    pub backend: String,
    /// Original identifier
    pub source_identifier: String,
    /// Local path to model directory
    pub path: PathBuf,
    /// Cached timestamp (UNIX epoch)
    pub cached_at: u64,
    /// Optional checksum for validation
    pub checksum: Option<String>,
    /// Labels file path
    pub labels_path: Option<PathBuf>,
}

impl CachedModel {
    /// Check if cache entry is expired (7-day TTL).
    pub fn is_expired(&self) -> bool {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        now - self.cached_at > CACHE_TTL_SECS
    }

    /// Get age in seconds.
    pub fn age_secs(&self) -> u64 {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        now - self.cached_at
    }
}

/// Model cache manager.
#[derive(Debug, Clone)]
pub struct ModelCache {
    /// Cache directory path
    cache_dir: PathBuf,
    /// HTTP client for downloads
    http: reqwest::Client,
}

impl ModelCache {
    /// Get cache directory following priority:
    /// 1. VT_INFER_CACHE_DIR environment variable
    /// 2. VT_CACHE_DIR environment variable (legacy)
    /// 3. cache_dir from config file
    /// 4. ~/.cache/vt-infer (default)
    fn get_cache_dir(settings: &Settings) -> Result<PathBuf> {
        // Priority 1: VT_INFER_CACHE_DIR environment variable
        if let Ok(dir) = std::env::var(VT_INFER_CACHE_DIR_ENV) {
            let path = PathBuf::from(dir);
            tracing::debug!(
                "Using cache directory from {}: {}",
                VT_INFER_CACHE_DIR_ENV,
                path.display()
            );
            return Ok(path);
        }

        // Priority 2: VT_CACHE_DIR environment variable (legacy)
        if let Ok(dir) = std::env::var(VT_CACHE_DIR_ENV) {
            let path = PathBuf::from(dir);
            tracing::debug!(
                "Using cache directory from {}: {}",
                VT_CACHE_DIR_ENV,
                path.display()
            );
            return Ok(path);
        }

        // Priority 3: cache_dir from config file
        if let Some(ref dir) = settings.cache_dir {
            tracing::debug!("Using cache directory from config: {}", dir.display());
            return Ok(dir.clone());
        }

        // Priority 4: ~/.cache/vt-infer (default)
        let default_dir = cache_dir()
            .ok_or_else(|| VtCliError::Config("Cannot determine cache directory".to_string()))?
            .join(DEFAULT_CACHE_DIR_NAME);

        tracing::debug!("Using default cache directory: {}", default_dir.display());
        Ok(default_dir)
    }

    /// Create model cache from settings.
    pub fn new(settings: &Settings) -> Result<Self> {
        let cache_dir = Self::get_cache_dir(settings)?;

        // Create models subdirectory
        let models_dir = cache_dir.join("models");
        std::fs::create_dir_all(&models_dir)?;

        tracing::info!("Model cache directory: {}", models_dir.display());

        Ok(Self {
            cache_dir: models_dir,
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(300))
                .build()
                .expect("Failed to create HTTP client"),
        })
    }

    /// Create with explicit cache directory (for testing).
    pub fn with_dir(cache_dir: PathBuf) -> Self {
        std::fs::create_dir_all(&cache_dir).ok();
        Self {
            cache_dir,
            http: reqwest::Client::new(),
        }
    }

    /// Get cache directory path.
    pub fn dir(&self) -> &Path {
        &self.cache_dir
    }

    /// Get the default cache directory path (for reference).
    pub fn default_cache_dir() -> Result<PathBuf> {
        cache_dir()
            .ok_or_else(|| VtCliError::Config("Cannot determine cache directory".to_string()))
            .map(|d| d.join(DEFAULT_CACHE_DIR_NAME))
    }

    /// Check if model is cached and not expired.
    pub async fn has(&self, backend: &str, identifier: &str) -> Result<bool> {
        let meta_path = self.meta_path(backend, identifier);
        if !meta_path.exists() {
            return Ok(false);
        }

        // Read metadata and check expiration
        let cached: CachedModel = self.read_meta(&meta_path)?;
        Ok(!cached.is_expired())
    }

    /// Get cached model if exists and not expired.
    pub async fn get(&self, backend: &str, identifier: &str) -> Result<Option<CachedModel>> {
        let meta_path = self.meta_path(backend, identifier);
        if !meta_path.exists() {
            return Ok(None);
        }

        let cached: CachedModel = self.read_meta(&meta_path)?;
        if cached.is_expired() {
            // Remove expired cache
            self.remove(&cached)?;
            return Ok(None);
        }

        Ok(Some(cached))
    }

    /// Download and cache model from URL.
    ///
    /// Downloads ZIP package, extracts to cache directory,
    /// and stores metadata.
    pub async fn download_and_cache(
        &self,
        backend: &str,
        identifier: &str,
        url: &str,
        model_id: &str,
        checksum: Option<&str>,
    ) -> Result<CachedModel> {
        // Check if already cached
        if let Some(cached) = self.get(backend, identifier).await? {
            // Validate checksum if provided
            if let Some(expected) = checksum {
                if cached.checksum.as_deref() != Some(expected) {
                    // checksum mismatch, re-download
                    self.remove(&cached)?;
                } else {
                    return Ok(cached);
                }
            } else {
                return Ok(cached);
            }
        }

        println!("Downloading model {} from {}...", model_id, url);

        // Download
        let bytes = self.download(url).await?;

        // Validate checksum if provided
        if let Some(expected) = checksum {
            let actual = md5_hash(&bytes);
            if actual != expected {
                return Err(VtCliError::Api(format!(
                    "Checksum mismatch: expected {}, got {}",
                    expected, actual
                )));
            }
        }

        // Create model directory
        let model_dir = self.model_dir(backend, identifier);
        if model_dir.exists() {
            std::fs::remove_dir_all(&model_dir)?;
        }

        // Extract ZIP
        extract_zip(&bytes, &model_dir)?;

        // Find labels file
        let labels_path = find_labels_file(&model_dir);

        // Create cached metadata
        let cached = CachedModel {
            model_id: model_id.to_string(),
            backend: backend.to_string(),
            source_identifier: identifier.to_string(),
            path: model_dir,
            cached_at: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            checksum: checksum.map(|s| s.to_string()),
            labels_path,
        };

        // Save metadata
        self.save_meta(&cached)?;

        println!("Model cached at {}", cached.path.display());

        Ok(cached)
    }

    /// Remove cached model.
    pub fn remove(&self, cached: &CachedModel) -> Result<()> {
        // Remove model directory
        if cached.path.exists() {
            std::fs::remove_dir_all(&cached.path)?;
        }

        // Remove metadata file
        let meta_path = self.meta_path(&cached.backend, &cached.source_identifier);
        if meta_path.exists() {
            std::fs::remove_file(&meta_path)?;
        }

        Ok(())
    }

    /// Clear all cached models.
    pub fn clear_all(&self) -> Result<()> {
        for entry in std::fs::read_dir(&self.cache_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                std::fs::remove_dir_all(&path)?;
            } else if path.extension().map(|e| e == "json") == Some(true) {
                std::fs::remove_file(&path)?;
            }
        }
        Ok(())
    }

    /// List all cached models.
    pub fn list(&self) -> Result<Vec<CachedModel>> {
        let mut models = Vec::new();
        for entry in std::fs::read_dir(&self.cache_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().map(|e| e == "json") == Some(true) {
                if let Ok(cached) = self.read_meta(&path) {
                    models.push(cached);
                }
            }
        }
        Ok(models)
    }

    // --- Internal helpers ---

    fn cache_key(backend: &str, identifier: &str) -> String {
        // Normalize identifier for cache key
        let normalized = identifier.replace(['/', ':'], "_");
        format!("{}_{}", backend, normalized)
    }

    fn model_dir(&self, backend: &str, identifier: &str) -> PathBuf {
        self.cache_dir.join(Self::cache_key(backend, identifier))
    }

    fn meta_path(&self, backend: &str, identifier: &str) -> PathBuf {
        self.cache_dir
            .join(format!("{}.json", Self::cache_key(backend, identifier)))
    }

    fn read_meta(&self, path: &Path) -> Result<CachedModel> {
        let content = std::fs::read_to_string(path)?;
        let cached: CachedModel = serde_json::from_str(&content)?;
        Ok(cached)
    }

    fn save_meta(&self, cached: &CachedModel) -> Result<()> {
        let meta_path = self.meta_path(&cached.backend, &cached.source_identifier);
        let content = serde_json::to_string_pretty(cached)?;
        std::fs::write(&meta_path, content)?;
        Ok(())
    }

    async fn download(&self, url: &str) -> Result<Vec<u8>> {
        let response = self.http.get(url).send().await?;

        if !response.status().is_success() {
            return Err(VtCliError::Api(format!(
                "Download failed: HTTP {}",
                response.status()
            )));
        }

        Ok(response.bytes().await?.to_vec())
    }
}

/// Compute MD5 hash of bytes.
fn md5_hash(bytes: &[u8]) -> String {
    let digest = md5::compute(bytes);
    hex_encode(&digest.0)
}

/// Hex encode bytes.
fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Extract ZIP file to directory.
fn extract_zip(bytes: &[u8], target_dir: &Path) -> Result<()> {
    use std::io::Cursor;
    use zip::ZipArchive;

    std::fs::create_dir_all(target_dir)?;

    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)?;

    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let outpath = match file.enclosed_name() {
            Some(path) => target_dir.join(path),
            None => continue,
        };

        if file.name().ends_with('/') {
            // Directory
            std::fs::create_dir_all(&outpath)?;
        } else {
            // File
            if let Some(p) = outpath.parent() {
                if !p.exists() {
                    std::fs::create_dir_all(p)?;
                }
            }
            let mut outfile = std::fs::File::create(&outpath)?;
            std::io::copy(&mut file, &mut outfile)?;
        }
    }

    Ok(())
}

/// Find labels file in model directory (public for backend use).
pub fn find_labels_file(model_dir: &Path) -> Option<PathBuf> {
    // Common label file names
    for name in &["labels.txt", "labels.yaml", "classes.txt"] {
        let path = model_dir.join(name);
        if path.exists() {
            return Some(path);
        }
    }
    None
}
