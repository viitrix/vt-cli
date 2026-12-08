use crate::cli::auth::md5_hash;
use crate::cli::vt_client;
use crate::config::Settings;
use crate::error::Result;
use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum AuthAdminCommands {
    Whoami,
    Logout,
    Users {
        #[arg(short, long)]
        page: Option<i32>,
        #[arg(long)]
        page_size: Option<i32>,
    },
    CreateUser {
        username: String,
        password: String,
        #[arg(long)]
        nick_name: Option<String>,
        #[arg(long)]
        role_id: Option<String>,
    },
    UpdateUser {
        user_id: String,
        #[arg(long)]
        nick_name: Option<String>,
        #[arg(long)]
        state: Option<i32>,
    },
    DeleteUser {
        user_id: String,
        /// Skip confirmation (required in non-interactive sessions)
        #[arg(short = 'y', long)]
        yes: bool,
    },
    SetUserState {
        #[arg(required = true)]
        user_ids: Vec<String>,
        state: i32,
    },
    /// Get a single user by ID
    GetUser {
        user_id: String,
    },
    Roles,
    CreateRole {
        name: String,
        #[arg(long)]
        description: Option<String>,
    },
    UpdateRoleRights {
        role_id: String,
        rights: Vec<String>,
    },
    DeleteRole {
        role_id: String,
        /// Skip confirmation (required in non-interactive sessions)
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Get a single role by ID
    GetRole {
        role_id: String,
    },

    /// Update a role's name or description
    UpdateRoleInfo {
        role_id: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        description: Option<String>,
    },
    Rights,
    LoginLogs {
        #[arg(short, long)]
        page: Option<i32>,
        #[arg(long)]
        page_size: Option<i32>,
    },
    /// Reset a user's password (admin)
    ResetPassword {
        user_id: String,
        #[arg(long)]
        new_password: String,
    },
    Password {
        new_password: String,
        #[arg(long)]
        old_password: Option<String>,
    },
}

impl AuthAdminCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let client = vt_client(&settings)?;
        let svc = "vt.service.v1.AuthService";
        match self {
            AuthAdminCommands::Whoami => {
                let r: serde_json::Value = client
                    .unary_call(svc, "GetCurrentUser", &serde_json::json!({}))
                    .await?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r["data"]["user"]).unwrap_or_default()
                );
            }
            AuthAdminCommands::Logout => {
                let _: serde_json::Value = client
                    .unary_call(svc, "Logout", &serde_json::json!({}))
                    .await?;
                println!("Logged out");
            }
            AuthAdminCommands::Users { page, page_size } => {
                let r: serde_json::Value = client.unary_call(svc, "ListUsers", &serde_json::json!({ "page": page.unwrap_or(1), "pageSize": page_size.unwrap_or(20) })).await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["data"]);
                    return Ok(());
                }
                for u in r["data"].as_array().unwrap_or(&vec![]) {
                    println!("{}  {}  (role={})", u["id"], u["username"], u["roleName"]);
                }
            }
            AuthAdminCommands::CreateUser {
                username,
                password,
                nick_name,
                role_id,
            } => {
                let r: serde_json::Value = client.unary_call(svc, "CreateUser", &serde_json::json!({ "username": username, "password": md5_hash(password), "nickName": nick_name, "roleId": role_id })).await?;
                println!("created: {}", r["id"]);
            }
            AuthAdminCommands::UpdateUser {
                user_id,
                nick_name,
                state,
            } => {
                let _: serde_json::Value = client.unary_call(svc, "UpdateUser", &serde_json::json!({ "userId": user_id, "nickName": nick_name, "state": state })).await?;
                println!("updated");
            }
            AuthAdminCommands::DeleteUser { user_id, yes } => {
                crate::output::confirm_destructive(&format!("user '{user_id}'"), *yes)?;
                let _: serde_json::Value = client
                    .unary_call(svc, "DeleteUser", &serde_json::json!({ "userId": user_id }))
                    .await?;
                println!("deleted");
            }
            AuthAdminCommands::SetUserState { user_ids, state } => {
                let _: serde_json::Value = client
                    .unary_call(
                        svc,
                        "UpdateUserState",
                        &serde_json::json!({ "userIds": user_ids, "state": state }),
                    )
                    .await?;
                println!("state updated");
            }
            AuthAdminCommands::GetUser { user_id } => {
                let r: serde_json::Value = client
                    .unary_call(svc, "GetUser", &serde_json::json!({ "userId": user_id }))
                    .await?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r["data"]).unwrap_or_default()
                );
            }
            AuthAdminCommands::Roles => {
                let r: serde_json::Value = client
                    .unary_call(svc, "ListRoles", &serde_json::json!({}))
                    .await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["data"]);
                    return Ok(());
                }
                for x in r["data"].as_array().unwrap_or(&vec![]) {
                    println!("{} {} (state={})", x["id"], x["name"], x["state"]);
                }
            }
            AuthAdminCommands::CreateRole { name, description } => {
                let r: serde_json::Value = client
                    .unary_call(
                        svc,
                        "CreateRole",
                        &serde_json::json!({ "name": name, "description": description }),
                    )
                    .await?;
                println!("created: {}", r["id"]);
            }
            AuthAdminCommands::UpdateRoleRights { role_id, rights } => {
                let _: serde_json::Value = client
                    .unary_call(
                        svc,
                        "UpdateRoleRights",
                        &serde_json::json!({ "roleId": role_id, "rights": rights }),
                    )
                    .await?;
                println!("rights updated");
            }
            AuthAdminCommands::DeleteRole { role_id, yes } => {
                crate::output::confirm_destructive(&format!("role '{role_id}'"), *yes)?;
                let _: serde_json::Value = client
                    .unary_call(svc, "DeleteRole", &serde_json::json!({ "roleId": role_id }))
                    .await?;
                println!("deleted");
            }
            AuthAdminCommands::GetRole { role_id } => {
                let r: serde_json::Value = client
                    .unary_call(svc, "GetRole", &serde_json::json!({ "roleId": role_id }))
                    .await?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r["data"]).unwrap_or_default()
                );
            }
            AuthAdminCommands::UpdateRoleInfo {
                role_id,
                name,
                description,
            } => {
                let r: serde_json::Value = client.unary_call(svc, "UpdateRoleInfo", &serde_json::json!({ "roleId": role_id, "name": name, "description": description })).await?;
                println!("{}", r["message"]);
            }
            AuthAdminCommands::Rights => {
                let r: serde_json::Value = client
                    .unary_call(svc, "GetRightsTree", &serde_json::json!({}))
                    .await?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r["data"]).unwrap_or_default()
                );
            }
            AuthAdminCommands::LoginLogs { page, page_size } => {
                let r: serde_json::Value = client.unary_call(svc, "GetLoginLogs", &serde_json::json!({ "page": page.unwrap_or(1), "pageSize": page_size.unwrap_or(20) })).await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["data"]);
                    return Ok(());
                }
                for x in r["data"].as_array().unwrap_or(&vec![]) {
                    println!(
                        "{} {} {} {}",
                        x["username"], x["ip"], x["userAgent"], x["createdAt"]
                    );
                }
            }
            AuthAdminCommands::ResetPassword {
                user_id,
                new_password,
            } => {
                let r: serde_json::Value = client.unary_call(svc, "ResetUserPassword", &serde_json::json!({ "userId": user_id, "newPassword": md5_hash(new_password) })).await?;
                println!("{}", r["message"]);
            }
            AuthAdminCommands::Password {
                new_password,
                old_password,
            } => {
                let body = match old_password {
                    Some(o) => {
                        serde_json::json!({ "oldPassword": md5_hash(o), "newPassword": md5_hash(new_password) })
                    }
                    None => serde_json::json!({ "newPassword": md5_hash(new_password) }),
                };
                let _: serde_json::Value = client
                    .unary_call(
                        svc,
                        if old_password.is_some() {
                            "ChangePassword"
                        } else {
                            "ModifyPassword"
                        },
                        &body,
                    )
                    .await?;
                println!("password updated");
            }
        }
        Ok(())
    }
}
