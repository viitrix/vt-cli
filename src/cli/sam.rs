use crate::api::InferenceClient;
use crate::error::Result;
use crate::generated::{BoundingBox, PointPrompt, SamSegmentRequest};
use clap::Subcommand;
use colored::Colorize;

#[derive(Subcommand)]
pub enum SamCommands {
    Segment {
        image: String,
        /// Points as x,y:label (repeatable: --points 1,2:0 --points 3,4:1)
        #[arg(long)]
        points: Vec<String>,
        #[arg(long)]
        box_xyxy: Option<String>,
        #[arg(long)]
        model: Option<String>,
    },
}

impl SamCommands {
    pub async fn run(&self, client: &InferenceClient) -> Result<()> {
        match self {
            SamCommands::Segment {
                image,
                points,
                box_xyxy,
                model,
            } => {
                let mut pts = Vec::new();
                for p in points {
                    let (xy, label) = p.rsplit_once(':').unwrap_or((p.as_str(), "0"));
                    let (x, y) = xy.split_once(',').unwrap_or(("0", "0"));
                    pts.push(PointPrompt {
                        x: x.parse().unwrap_or(0.0),
                        y: y.parse().unwrap_or(0.0),
                        label: label.parse().unwrap_or(0),
                        ..Default::default()
                    });
                }
                let mut boxes = Vec::new();
                if let Some(b) = box_xyxy {
                    let c: Vec<f32> = b.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                    if c.len() == 4 {
                        boxes.push(BoundingBox {
                            x1: c[0],
                            y1: c[1],
                            x2: c[2],
                            y2: c[3],
                            ..Default::default()
                        });
                    }
                }
                let req = SamSegmentRequest {
                    image_data: crate::cli::infer::load_image(image).await?,
                    points: pts,
                    boxes,
                    model_id: model.clone(),
                    ..Default::default()
                };
                let resp = client.sam_segment(&req).await?;
                eprintln!("{} {} mask(s)", "✓".green(), resp.masks.len());
                for (i, s) in resp.scores.iter().enumerate() {
                    println!("  mask[{}] score={:.3}", i, s);
                }
            }
        }
        Ok(())
    }
}
