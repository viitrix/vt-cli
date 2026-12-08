use crate::api::InferenceClient;
use crate::error::Result;
use crate::generated::{ClipCompareRequest, ClipImageRequest, ClipTextRequest};
use clap::Subcommand;

#[derive(Subcommand)]
pub enum ClipCommands {
    EmbedImage {
        image: String,
        #[arg(long)]
        model: Option<String>,
        #[arg(short, long)]
        output: String,
    },
    EmbedText {
        text: String,
        #[arg(long)]
        model: Option<String>,
        #[arg(short, long)]
        output: String,
    },
    Compare {
        #[arg(long)]
        image: String,
        #[arg(long)]
        text: Option<String>,
        #[arg(long)]
        image2: Option<String>,
        #[arg(long)]
        model: Option<String>,
    },
}

impl ClipCommands {
    pub async fn run(&self, client: &InferenceClient) -> Result<()> {
        match self {
            ClipCommands::EmbedImage {
                image,
                model,
                output,
            } => {
                let req = ClipImageRequest {
                    image_data: crate::cli::infer::load_image(image).await?,
                    model_id: model.clone(),
                    ..Default::default()
                };
                let resp = client.clip_embed_image(&req).await?;
                print_embedding(&resp.embedding, output);
            }
            ClipCommands::EmbedText {
                text,
                model,
                output,
            } => {
                let req = ClipTextRequest {
                    text: text.clone(),
                    model_id: model.clone(),
                    ..Default::default()
                };
                let resp = client.clip_embed_text(&req).await?;
                print_embedding(&resp.embedding, output);
            }
            ClipCommands::Compare {
                image,
                text,
                image2,
                model,
            } => {
                if text.is_none() && image2.is_none() {
                    return Err(crate::error::VtCliError::InvalidInput(
                        "compare requires --text and/or --image2".into(),
                    ));
                }
                let req = ClipCompareRequest {
                    image_data: crate::cli::infer::load_image(image).await?,
                    text: text.clone(),
                    other_image_data: match image2 {
                        Some(p) => Some(crate::cli::infer::load_image(p).await?),
                        None => None,
                    },
                    model_id: model.clone(),
                    ..Default::default()
                };
                let resp = client.clip_compare(&req).await?;
                println!("similarity: {:.4}", resp.similarity);
            }
        }
        Ok(())
    }
}

fn print_embedding(v: &[f32], output: &str) {
    if output == "json" {
        println!("{}", serde_json::to_string_pretty(v).unwrap());
    } else {
        println!(
            "[{}]",
            v.iter()
                .map(|x| format!("{:.4}", x))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
}
