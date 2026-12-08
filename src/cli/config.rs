use clap::Subcommand;
use colored::Colorize;

use crate::config::{mutate_config_file, Settings};
use crate::error::{Result, VtCliError};

pub const CONFIG_KEYS: &[&str] = &[
    "server",
    "inference-server",
    "inference-api-key",
    "cache-dir",
    "output",
];

#[derive(Subcommand)]
pub enum ConfigCommands {
    /// Print one config value
    Get { key: String },
    /// Set a config value (whitelisted keys only; credentials go through `auth`)
    Set { key: String, value: String },
    /// List all config values (secrets masked)
    List,
    /// Print the config file path
    Path,
}

impl ConfigCommands {
    pub async fn run(&self) -> Result<()> {
        let mut settings = Settings::new()?;
        match self {
            Self::Path => {
                println!("{}", Settings::config_path()?.display());
            }
            Self::Get { key } => {
                if key == "token" || key == "api-key" {
                    return Err(VtCliError::Config(
                        "credentials are managed by `auth login` / `auth api-key use`".to_string(),
                    ));
                }
                let value = self.lookup(&settings, key)?;
                println!("{value}");
            }
            Self::Set { key, value } => {
                if key == "token" || key == "api-key" {
                    return Err(VtCliError::Config(
                        "credentials are managed by `auth login` / `auth api-key use`".to_string(),
                    ));
                }
                // assign() is reused for validation only; the mutation below
                // is file-scoped via mutate_config_file, which serializes the
                // env-merged Settings never — an env value such as VT_TOKEN
                // cannot leak into the plaintext config file.
                self.assign(&mut settings, key, value)?;
                let key: &str = key;
                let value: &str = value;
                mutate_config_file(|root| {
                    // mutate_config_file rejects non-mapping roots before
                    // invoking this edit.
                    let map = match root {
                        serde_yaml::Value::Mapping(map) => map,
                        _ => return,
                    };
                    let (yaml_key, sub_key) = match key {
                        "server" => ("server", None),
                        "inference-server" => ("inference_server", None),
                        "inference-api-key" => ("inference_api_key", None),
                        "cache-dir" => ("cache_dir", None),
                        "output" => ("output", Some("format")),
                        // assign() above already rejected unknown keys.
                        _ => return,
                    };
                    match sub_key {
                        Some(sub) => {
                            let section = map
                                .entry(serde_yaml::Value::String(yaml_key.into()))
                                .or_insert_with(|| {
                                    serde_yaml::Value::Mapping(serde_yaml::Mapping::new())
                                });
                            match section {
                                serde_yaml::Value::Mapping(section_map) => {
                                    section_map.insert(
                                        serde_yaml::Value::String(sub.into()),
                                        serde_yaml::Value::String(value.into()),
                                    );
                                }
                                // Hand-edited non-mapping section: replace it
                                // with the canonical shape instead of failing.
                                other => {
                                    let mut replacement = serde_yaml::Mapping::new();
                                    replacement.insert(
                                        serde_yaml::Value::String(sub.into()),
                                        serde_yaml::Value::String(value.into()),
                                    );
                                    *other = serde_yaml::Value::Mapping(replacement);
                                }
                            }
                        }
                        None => {
                            map.insert(
                                serde_yaml::Value::String(yaml_key.into()),
                                serde_yaml::Value::String(value.into()),
                            );
                        }
                    }
                })?;
                eprintln!("{} {key} saved", "✓".green());
            }
            Self::List => {
                for k in CONFIG_KEYS {
                    let v = self.lookup(&settings, k)?;
                    let shown = if *k == "inference-api-key" && !v.is_empty() {
                        "***".to_string()
                    } else {
                        v
                    };
                    println!("{k} = {shown}");
                }
            }
        }
        Ok(())
    }

    fn lookup(&self, settings: &Settings, key: &str) -> Result<String> {
        Ok(match key {
            "server" => settings.server.clone().unwrap_or_default(),
            "inference-server" => settings.inference_server.clone().unwrap_or_default(),
            "inference-api-key" => settings.inference_api_key.clone().unwrap_or_default(),
            "cache-dir" => settings
                .cache_dir
                .clone()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            "output" => settings.output.format.clone(),
            other => {
                return Err(VtCliError::Config(format!(
                    "unknown config key '{other}'; valid keys: {}",
                    CONFIG_KEYS.join(", ")
                )))
            }
        })
    }

    fn assign(&self, settings: &mut Settings, key: &str, value: &str) -> Result<()> {
        match key {
            "server" => settings.server = Some(value.to_string()),
            "inference-server" => settings.inference_server = Some(value.to_string()),
            "inference-api-key" => settings.inference_api_key = Some(value.to_string()),
            "cache-dir" => settings.cache_dir = Some(std::path::PathBuf::from(value)),
            "output" => {
                if value != "table" && value != "json" {
                    return Err(VtCliError::Config(
                        "output must be 'table' or 'json'".to_string(),
                    ));
                }
                settings.output.format = value.to_string();
            }
            other => {
                return Err(VtCliError::Config(format!(
                    "unknown config key '{other}'; valid keys: {}",
                    CONFIG_KEYS.join(", ")
                )))
            }
        }
        Ok(())
    }
}
