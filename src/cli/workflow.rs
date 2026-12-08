use clap::Subcommand;
use colored::Colorize;

use crate::api::InferenceClient;
use crate::config::Settings;
use crate::error::Result;
use crate::generated::{
    value_oneof, ExecuteWorkflowRequest, ValidateWorkflowRequest, Value, WorkflowDefinition,
    WorkflowStep,
};

#[derive(Subcommand)]
pub enum WorkflowCommands {
    /// List available workflow blocks
    ListBlocks,
    /// Execute a workflow defined in a JSON file
    Execute {
        /// Path to workflow definition JSON file
        definition: String,
        /// Input key=value pairs for the workflow (repeatable)
        #[arg(short, long)]
        input: Vec<String>,
    },
    /// Validate a workflow definition JSON file
    Validate {
        /// Path to workflow definition JSON file
        definition: String,
    },
}

/// Parse a workflow definition JSON document into an `ExecuteWorkflowRequest`.
///
/// Accepts either a bare array of step objects or an object with a `steps`
/// array (the shape emitted by the inference server / proto).
pub fn load_workflow_from_json(json: &str) -> Result<ExecuteWorkflowRequest> {
    let root: serde_json::Value = serde_json::from_str(json)?;
    let steps: Vec<serde_json::Value> = match root {
        serde_json::Value::Array(items) => items,
        serde_json::Value::Object(map) => match map.get("steps") {
            None => {
                return Err(crate::error::VtCliError::InvalidInput(
                    "[parse-error] workflow JSON must be an array of steps or an object with a 'steps' array"
                        .to_string(),
                ))
            }
            Some(serde_json::Value::Array(items)) => items.clone(),
            Some(_) => {
                return Err(crate::error::VtCliError::InvalidInput(
                    "[parse-error] 'steps' must be an array of workflow steps".to_string(),
                ))
            }
        },
        _ => {
            return Err(crate::error::VtCliError::InvalidInput(
                "[parse-error] workflow JSON must be an array of steps or an object with a 'steps' array"
                    .to_string(),
            ))
        }
    };

    let mut out = Vec::new();
    for s in steps {
        let id = s["id"].as_str().unwrap_or("").to_string();
        let block_type = s["block_type"].as_str().unwrap_or("").to_string();
        let mut inputs: buffa::__private::HashMap<String, Value> = Default::default();
        if let Some(map) = s["inputs"].as_object() {
            for (k, v) in map {
                inputs.insert(k.clone(), json_value_to_value(v));
            }
        }
        let outputs = s["outputs"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        out.push(WorkflowStep {
            id,
            block_type,
            inputs,
            outputs,
            ..Default::default()
        });
    }
    Ok(ExecuteWorkflowRequest {
        definition: Some(WorkflowDefinition {
            steps: out,
            ..Default::default()
        })
        .into(),
        inputs: Default::default(),
        ..Default::default()
    })
}

fn json_value_to_value(v: &serde_json::Value) -> Value {
    let oneof = match v {
        serde_json::Value::String(s) => value_oneof::Value::StringValue(s.clone()),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                value_oneof::Value::IntValue(i)
            } else {
                value_oneof::Value::FloatValue(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::Bool(b) => value_oneof::Value::BoolValue(*b),
        _ => value_oneof::Value::StringValue(v.to_string()),
    };
    Value {
        value: Some(oneof),
        ..Default::default()
    }
}

impl WorkflowCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let server = settings.get_inference_server()?;
        let client = InferenceClient::new(&server, settings.get_inference_api_key().as_deref());

        match self {
            WorkflowCommands::ListBlocks => {
                eprintln!("Fetching workflow blocks...");
                let response = client.list_blocks().await?;
                #[derive(serde::Serialize, tabled::Tabled)]
                struct BlockRow {
                    block_type: String,
                    name: String,
                }
                let rows: Vec<BlockRow> = response
                    .blocks
                    .iter()
                    .map(|b| BlockRow {
                        block_type: b.block_type.clone(),
                        name: b.name.clone(),
                    })
                    .collect();
                if rows.is_empty()
                    && crate::output::output_format() == crate::output::OutputFormat::Table
                {
                    eprintln!("No blocks available.");
                    return Ok(());
                }
                if !rows.is_empty() {
                    eprintln!("Available blocks:");
                }
                crate::output::print_list(&rows, crate::output::output_format());
            }

            WorkflowCommands::Execute { definition, input } => {
                let mut req =
                    load_workflow_from_json(&tokio::fs::read_to_string(definition).await?)?;
                for kv in input {
                    if let Some((k, v)) = kv.split_once('=') {
                        req.inputs.insert(
                            k.into(),
                            json_value_to_value(&serde_json::Value::String(v.into())),
                        );
                    }
                }
                let resp = client.execute_workflow(&req).await?;
                println!("workflow_id: {}", resp.workflow_id);
                println!("steps: {}", resp.steps_executed);
                println!("time_ms: {:.1}", resp.execution_time_ms);
                for (k, v) in &resp.outputs {
                    println!("output {} = {:?}", k, v);
                }
            }

            WorkflowCommands::Validate { definition } => {
                let req = load_workflow_from_json(&tokio::fs::read_to_string(definition).await?)?;
                let resp = client
                    .validate_workflow(&ValidateWorkflowRequest {
                        definition: req.definition,
                        ..Default::default()
                    })
                    .await?;
                if resp.valid {
                    eprintln!("{} Workflow valid", "✓".green());
                } else {
                    for e in &resp.errors {
                        eprintln!(
                            "  [{}] {} {}",
                            e.code,
                            e.step_id.as_deref().unwrap_or(""),
                            e.message
                        );
                    }
                }
            }
        }

        Ok(())
    }
}
