use crate::cli::vt_client;
use crate::config::Settings;
use crate::error::Result;
use base64::Engine;
use clap::Subcommand;

#[derive(Subcommand)]
pub enum UploadCommands {
    /// Upload a single file chunk (connect JSON codec base64-decodes `data` into bytes)
    Chunk {
        upload_id: String,
        #[arg(long)]
        chunk_index: i32,
        #[arg(long)]
        total_chunks: i32,
        /// Path to the chunk file to upload
        #[arg(long)]
        data: String,
        #[arg(long)]
        filename: Option<String>,
    },
    /// Merge uploaded chunks into a final file
    Merge {
        upload_id: String,
        #[arg(long)]
        filename: String,
        #[arg(long)]
        total_chunks: i32,
        #[arg(long)]
        dataset_id: Option<String>,
        #[arg(long)]
        label_task_id: Option<String>,
    },
    /// Delete an upload session and its temp chunks
    Delete {
        upload_id: String,
        /// Skip confirmation (required in non-interactive sessions)
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Import data from an existing (server-side) dataset
    ImportExisting {
        /// Server-side path to import
        path: String,
        #[arg(long)]
        dataset_id: Option<String>,
    },
    /// Import from a stream URL
    ImportStream { stream_url: String },
    /// Get an example file URL (1200 detection / 1100 classification / 1300 segmentation)
    Example {
        #[arg(long)]
        label_type: Option<i32>,
    },
}

impl UploadCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let client = vt_client(&settings)?;
        let svc = "vt.service.v1.UploadService";
        match self {
            UploadCommands::Chunk {
                upload_id,
                chunk_index,
                total_chunks,
                data,
                filename,
            } => {
                let bytes = std::fs::read(data)?;
                let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                let r: serde_json::Value = client.unary_call(svc, "UploadChunk", &serde_json::json!({ "uploadId": upload_id, "chunkIndex": chunk_index, "totalChunks": total_chunks, "data": b64, "filename": filename })).await?;
                println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
            }
            UploadCommands::Merge {
                upload_id,
                filename,
                total_chunks,
                dataset_id,
                label_task_id,
            } => {
                let r: serde_json::Value = client.unary_call(svc, "MergeChunks", &serde_json::json!({ "uploadId": upload_id, "filename": filename, "totalChunks": total_chunks, "datasetId": dataset_id, "labelTaskId": label_task_id })).await?;
                println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
            }
            UploadCommands::Delete { upload_id, yes } => {
                crate::output::confirm_destructive(&format!("upload '{upload_id}'"), *yes)?;
                let _: serde_json::Value = client
                    .unary_call(
                        svc,
                        "DeleteUpload",
                        &serde_json::json!({ "uploadId": upload_id }),
                    )
                    .await?;
                println!("deleted");
            }
            UploadCommands::ImportExisting { path, dataset_id } => {
                let r: serde_json::Value = client
                    .unary_call(
                        svc,
                        "ImportExisting",
                        &serde_json::json!({ "path": path, "datasetId": dataset_id }),
                    )
                    .await?;
                println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
            }
            UploadCommands::ImportStream { stream_url } => {
                let r: serde_json::Value = client
                    .unary_call(
                        svc,
                        "ImportStream",
                        &serde_json::json!({ "streamUrl": stream_url }),
                    )
                    .await?;
                println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
            }
            UploadCommands::Example { label_type } => {
                let r: serde_json::Value = client
                    .unary_call(
                        svc,
                        "GetExampleFile",
                        &serde_json::json!({ "labelType": label_type }),
                    )
                    .await?;
                println!("{} {}", r["filename"], r["url"]);
            }
        }
        Ok(())
    }
}
