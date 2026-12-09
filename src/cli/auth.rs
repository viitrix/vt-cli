use crate::api::connect_client::VTClient;
use crate::config::{mutate_config_file, Settings};
use crate::error::{Result, VtCliError};
use clap::Subcommand;
use colored::Colorize;
use dialoguer::{Input, Password};
use md5;

/// Hash password with MD5 before sending to backend.
pub(crate) fn md5_hash(input: &str) -> String {
    format!("{:x}", md5::compute(input.as_bytes()))
}

/// Create a login request with MD5-hashed password.
fn create_login_request(username: String, password: &str) -> serde_json::Value {
    let password_hash = md5_hash(password);
    serde_json::json!({
        "username": username,
        "password": password_hash
    })
}

#[derive(Debug, Subcommand)]
pub enum AuthCommands {
    /// Login to VT platform
    Login {
        /// Server URL (e.g., http://localhost:23027)
        #[arg(short, long, env = "VT_SERVER")]
        server: Option<String>,

        /// Username
        #[arg(short, long)]
        user: Option<String>,

        /// Password
        #[arg(short, long)]
        password: Option<String>,

        /// Device authorization flow: print a URL, wait for approval in the
        /// browser, then save the issued token (used by WorkBuddy connectors)
        #[arg(long)]
        device: bool,
    },

    /// Logout and clear saved credentials
    Logout,

    /// Show current auth/config state
    Status,

    /// Manage API keys
    #[command(subcommand)]
    ApiKey(ApiKeyCommands),

    /// Admin operations (users, roles, rights, password, login logs)
    #[command(subcommand)]
    Admin(crate::cli::auth_ops::AuthAdminCommands),
}

#[derive(Debug, Subcommand)]
pub enum ApiKeyCommands {
    /// Create a new API key
    Create {
        /// API key name
        #[arg(short, long, default_value = "cli-key")]
        name: String,

        /// Expiration in days (0 for no expiration)
        #[arg(short, long, default_value = "0")]
        expires_in_days: i64,
    },

    /// List API keys
    List,

    /// Use an API key for authentication
    Use {
        /// API key value
        #[arg(short, long)]
        key: String,
    },

    /// Validate current API key
    Validate,
}

impl AuthCommands {
    pub async fn run(&self) -> Result<()> {
        match self {
            AuthCommands::Login {
                server,
                user,
                password,
                device,
            } => {
                if *device {
                    self.login_device(server.clone()).await
                } else {
                    self.login(server.clone(), user.clone(), password.clone())
                        .await
                }
            }
            AuthCommands::Logout => self.logout().await,
            AuthCommands::Status => self.status().await,
            AuthCommands::ApiKey(cmd) => self.handle_api_key(cmd).await,
            AuthCommands::Admin(cmd) => cmd.run().await,
        }
    }

    async fn handle_api_key(&self, cmd: &ApiKeyCommands) -> Result<()> {
        match cmd {
            ApiKeyCommands::Create {
                name,
                expires_in_days,
            } => self.create_api_key(name, *expires_in_days).await,
            ApiKeyCommands::List => self.list_api_keys().await,
            ApiKeyCommands::Use { key } => self.use_api_key(key).await,
            ApiKeyCommands::Validate => self.validate_api_key().await,
        }
    }

    async fn login(
        &self,
        server: Option<String>,
        user: Option<String>,
        password: Option<String>,
    ) -> Result<()> {
        let settings = Settings::new().unwrap_or_default();

        // Prompt for server if not provided
        let server_url = match server {
            Some(s) => s,
            None => {
                let default = settings
                    .server
                    .clone()
                    .unwrap_or_else(|| "http://localhost:23027".to_string());
                Input::new()
                    .with_prompt("Server URL")
                    .default(default)
                    .interact()?
            }
        };

        // Prompt for username if not provided
        let username = match user {
            Some(u) => u,
            None => Input::new().with_prompt("Username").interact()?,
        };

        // Prompt for password if not provided
        let password = match password {
            Some(p) => p,
            None => Password::new().with_prompt("Password").interact()?,
        };

        // Perform login via ConnectRPC
        eprintln!("Logging in to {}...", server_url);

        let client = VTClient::from_server(&server_url, None)?;
        let login_body = create_login_request(username.clone(), &password);

        let login_result: serde_json::Value = client.auth().login(&login_body).await?;

        let success = login_result
            .get("success")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !success {
            return Err(VtCliError::Auth("Login failed".to_string()));
        }

        let data = login_result
            .get("data")
            .ok_or_else(|| VtCliError::Auth("No data in login response".to_string()))?;

        let token = data
            .get("token")
            .and_then(|v| v.as_str())
            .ok_or_else(|| VtCliError::Auth("No token in response".to_string()))?
            .to_string();

        let user_id = data
            .get("user")
            .and_then(|u| u.get("id"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        // Persist exactly the login results, file-scoped: the env-merged
        // Settings struct is never serialized (VT_* env values would leak
        // into the plaintext config file).
        mutate_config_file(|root| {
            root["server"] = serde_yaml::Value::String(server_url.clone());
            root["token"] = serde_yaml::Value::String(token);
            root["default_user_id"] = serde_yaml::Value::String(user_id);
        })?;

        eprintln!("Login successful!");
        eprintln!("Configuration saved to {:?}", Settings::config_path()?);

        Ok(())
    }

    /// Device authorization flow: start, print the URL, poll, save the token.
    async fn login_device(&self, server: Option<String>) -> Result<()> {
        use std::time::{Duration, Instant};

        let settings = Settings::new().unwrap_or_default();
        let server_url = match server.or(settings.server.clone()) {
            Some(s) => s,
            None => {
                return Err(VtCliError::Auth(
                    "server URL required for --device: pass --server <URL>".to_string(),
                ))
            }
        };
        let base = server_url.trim_end_matches('/').to_string();
        let http = reqwest::Client::new();

        let start: serde_json::Value = http
            .post(format!("{base}/api/device/start"))
            .json(&serde_json::json!({}))
            .send()
            .await
            .map_err(|e| VtCliError::Auth(format!("device start failed: {e}")))?
            .error_for_status()
            .map_err(|e| VtCliError::Auth(format!("device start failed: {e}")))?
            .json()
            .await
            .map_err(|e| VtCliError::Auth(format!("device start response: {e}")))?;

        let code = start
            .get("code")
            .and_then(|v| v.as_str())
            .ok_or_else(|| VtCliError::Auth("device start: no code in response".to_string()))?
            .to_string();
        let uri = start
            .get("verification_uri")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                VtCliError::Auth("device start: no verification_uri in response".to_string())
            })?
            .to_string();
        let interval = start.get("interval").and_then(|v| v.as_u64()).unwrap_or(3);
        let expires_in = start
            .get("expires_in")
            .and_then(|v| v.as_u64())
            .unwrap_or(600);

        // The URL must be on its own line: WorkBuddy extracts it from stdout.
        println!("{uri}");
        eprintln!("Open the URL above and approve this device; waiting for approval...");

        let deadline = Instant::now() + Duration::from_secs(expires_in);
        loop {
            if Instant::now() >= deadline {
                return Err(VtCliError::Auth("device authorization timed out".to_string()));
            }
            tokio::time::sleep(Duration::from_secs(interval.max(1))).await;

            let resp = http
                .post(format!("{base}/api/device/token"))
                .json(&serde_json::json!({ "code": code }))
                .send()
                .await
                .map_err(|e| VtCliError::Auth(format!("device poll failed: {e}")))?;

            if resp.status() == reqwest::StatusCode::ACCEPTED {
                continue;
            }
            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                return Err(VtCliError::Auth(format!(
                    "device authorization failed ({status}): {body}"
                )));
            }

            let body: serde_json::Value = resp
                .json()
                .await
                .map_err(|e| VtCliError::Auth(format!("device token response: {e}")))?;
            let token = body
                .get("token")
                .and_then(|v| v.as_str())
                .ok_or_else(|| VtCliError::Auth("device token: no token in response".to_string()))?
                .to_string();
            let user_id = body
                .get("user")
                .and_then(|u| u.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            mutate_config_file(|root| {
                root["server"] = serde_yaml::Value::String(server_url.clone());
                root["token"] = serde_yaml::Value::String(token);
                root["default_user_id"] = serde_yaml::Value::String(user_id);
            })?;
            eprintln!("Login successful!");
            eprintln!("Configuration saved to {:?}", Settings::config_path()?);
            return Ok(());
        }
    }

    async fn status(&self) -> Result<()> {
        let settings = Settings::new()?;
        println!(
            "Server: {}",
            settings.server.as_deref().unwrap_or("(not set)")
        );
        // get_api_key() also honors VT_API_KEY; has_api_key() checks the config field only.
        let mut method = if settings.get_api_key().is_some() {
            "api-key"
        } else if settings.token.is_some() {
            "token"
        } else {
            "not authenticated"
        };
        let mut verified = true;
        if method != "not authenticated" {
            let server = settings.get_server()?;
            let token = settings.get_token().ok();
            let client = VTClient::from_server(&server, token.as_deref())?;
            let result: Result<serde_json::Value> =
                client.auth().get_current_user(&serde_json::json!({})).await;
            match result {
                Ok(user) => {
                    // GetCurrentUser returns AuthTokenResponse whose data wraps
                    // the UserData message: data.user.{id,username} (protojson
                    // camelCase; bare scalars keep their lowercase names).
                    let name = user
                        .get("data")
                        .and_then(|d| d.get("user"))
                        .and_then(|u| u.get("username"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("-");
                    let id = user
                        .get("data")
                        .and_then(|d| d.get("user"))
                        .and_then(|u| u.get("id"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("-");
                    println!("User: {name} (id {id})");
                }
                Err(e) => {
                    // A stored token that the server rejects (expired/revoked)
                    // must not be reported as authenticated: CLI connectors poll
                    // this command to decide whether the user is still connected.
                    // A transient/network failure is different and keeps the
                    // stored state, so a flaky link does not log the user out.
                    let text = e.to_string().to_lowercase();
                    // Different transports phrase a rejected credential
                    // differently ("Unauthenticated", "Invalid token", HTTP 401).
                    let rejected = ["unauthenticated", "invalid token", "not authenticated", "401"]
                        .iter()
                        .any(|needle| text.contains(needle));
                    if rejected {
                        eprintln!("User: (credentials rejected: {e})");
                        method = "expired";
                        verified = false;
                    } else {
                        eprintln!("User: (unavailable: {e})");
                    }
                }
            }
        }
        println!("Auth: {method}");
        println!("Config: {}", Settings::config_path()?.display());
        if !verified {
            return Err(VtCliError::Auth(
                "stored credentials are no longer valid; run 'vt-cli auth login' again".to_string(),
            ));
        }
        Ok(())
    }

    async fn logout(&self) -> Result<()> {
        let mut settings = Settings::new()?;

        if settings.token.is_none() {
            eprintln!("Not logged in.");
            return Ok(());
        }

        // Get server URL and token for API call
        let server_url = match settings.server.clone() {
            Some(s) => s,
            None => {
                settings.clear_token()?;
                eprintln!("Logged out successfully (local only).");
                return Ok(());
            }
        };

        let token = settings.token.clone().unwrap();

        // Call backend logout via ConnectRPC
        let client = VTClient::from_server(&server_url, Some(&token))?;
        let result: std::result::Result<serde_json::Value, _> =
            client.auth().logout(&serde_json::json!({})).await;

        // Clear local token regardless of API result
        settings.clear_token()?;

        match result {
            Ok(_) => eprintln!("Logged out successfully."),
            Err(e) => {
                eprintln!("Warning: Backend logout failed: {}", e);
                eprintln!("Logged out locally.");
            }
        }

        Ok(())
    }

    async fn create_api_key(&self, name: &str, expires_in_days: i64) -> Result<()> {
        let settings = Settings::new()?;
        let server_url = settings.get_server()?;
        let token = settings.get_token().ok();

        if token.is_none() {
            return Err(VtCliError::Auth(
                "Not authenticated. Please login first.".to_string(),
            ));
        }

        let client = VTClient::from_server(&server_url, token.as_deref())?;
        let mut body = serde_json::json!({"name": name});
        if expires_in_days > 0 {
            body["expiresInDays"] = serde_json::json!(expires_in_days);
        }

        let result: serde_json::Value = client.auth().create_api_key(&body).await?;

        let success = result
            .get("success")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !success {
            return Err(VtCliError::Auth("Failed to create API key".to_string()));
        }

        if let Some(data) = result.get("data") {
            let key_id = data.get("id").and_then(|v| v.as_str()).unwrap_or("-");
            let key_name = data.get("name").and_then(|v| v.as_str()).unwrap_or("-");
            let key_value = data.get("key").and_then(|v| v.as_str()).unwrap_or("-");

            eprintln!("{} API key created successfully!", "✓".green());
            println!("  ID: {}", key_id);
            println!("  Name: {}", key_name);
            println!("  Key: {}", key_value);
            eprintln!("\n⚠️  Save this key securely! It will not be shown again.");

            let mut settings = Settings::new()?;
            settings.set_api_key(key_value.to_string())?;
            eprintln!("\nAPI key saved to config for future use.");
        }

        Ok(())
    }

    async fn list_api_keys(&self) -> Result<()> {
        let settings = Settings::new()?;
        let server_url = settings.get_server()?;
        let token = settings.get_token().ok();

        if token.is_none() {
            return Err(VtCliError::Auth(
                "Not authenticated. Please login first.".to_string(),
            ));
        }

        let client = VTClient::from_server(&server_url, token.as_deref())?;
        let result: serde_json::Value = client.auth().list_api_keys(&serde_json::json!({})).await?;

        if crate::output::output_format() == crate::output::OutputFormat::Json {
            crate::output::print_raw_json(&result["data"]);
            return Ok(());
        }

        let keys = result.get("data").and_then(|v| v.as_array());
        match keys {
            Some(k) if k.is_empty() => eprintln!("No API keys found."),
            Some(k) => {
                eprintln!("API Keys:\n");
                for key in k {
                    let id = key.get("id").and_then(|v| v.as_str()).unwrap_or("-");
                    let name = key.get("name").and_then(|v| v.as_str()).unwrap_or("-");
                    let created = key.get("createdAt").and_then(|v| v.as_i64()).unwrap_or(0);
                    let expires = key.get("expiresAt").and_then(|v| v.as_i64());

                    let created_str = chrono::DateTime::from_timestamp(created, 0)
                        .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
                        .unwrap_or_else(|| "-".to_string());

                    let expires_str = expires
                        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
                        .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
                        .unwrap_or_else(|| "Never".to_string());

                    println!(
                        "  {}  {}  Created: {}  Expires: {}",
                        id, name, created_str, expires_str
                    );
                }
            }
            None => eprintln!("No API keys found."),
        }

        Ok(())
    }

    async fn use_api_key(&self, key: &str) -> Result<()> {
        let mut settings = Settings::new()?;
        settings.set_api_key(key.to_string())?;
        eprintln!("{} API key saved to config.", "✓".green());
        eprintln!("  Key: {}...", &key[..20.min(key.len())]);
        Ok(())
    }

    async fn validate_api_key(&self) -> Result<()> {
        let settings = Settings::new()?;

        if settings.get_api_key().is_none() {
            eprintln!("No API key configured.");
            return Ok(());
        }

        let server_url = settings.get_server()?;
        let api_key = settings.get_api_key().unwrap();

        let client = VTClient::from_server(&server_url, Some(&api_key))?;
        let result: std::result::Result<serde_json::Value, _> =
            client.auth().get_current_user(&serde_json::json!({})).await;

        match result {
            Ok(_) => println!("{} API key is valid.", "✓".green()),
            Err(_) => println!("{} API key is invalid or expired.", "✗".red()),
        }

        Ok(())
    }
}
