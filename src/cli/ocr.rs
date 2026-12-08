use crate::api::InferenceClient;
use crate::error::Result;
use crate::generated::OcrRequest;
use clap::Subcommand;
use colored::Colorize;

#[derive(Subcommand)]
pub enum OcrCommands {
    Recognize {
        image: String,
        #[arg(long)]
        lang: Vec<String>,
        #[arg(long)]
        model: Option<String>,
    },
}

impl OcrCommands {
    pub async fn run(&self, client: &InferenceClient) -> Result<()> {
        match self {
            OcrCommands::Recognize { image, lang, model } => {
                let req = OcrRequest {
                    image_data: crate::cli::infer::load_image(image).await?,
                    languages: lang.clone(),
                    model_id: model.clone(),
                    ..Default::default()
                };
                let resp = client.ocr_recognize(&req).await?;
                eprintln!(
                    "{} OCR confidence {:.0}%",
                    "✓".green(),
                    resp.confidence * 100.0
                );
                println!("{}", resp.text);
            }
        }
        Ok(())
    }
}
