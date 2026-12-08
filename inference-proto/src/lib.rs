//! Inference proto definitions
//!
//! 提供 proto 文件路径常量，供 cli 和 inference crate 使用。

/// Proto 文件目录路径
pub const PROTO_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/proto");

/// Inference proto 文件路径
pub const INFERENCE_PROTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/proto/inference.proto");
