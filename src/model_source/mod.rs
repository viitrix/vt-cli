//! Model source caching for downloaded models.
//!
//! `vt infer cache` manages the local model cache via `ModelCache`.

mod cache;

pub use cache::{find_labels_file, CachedModel, ModelCache};
