use crate::cli::vt_client;
use crate::config::Settings;
use crate::error::Result;
use clap::Subcommand;

#[derive(Subcommand)]
pub enum DeviceCommands {
    List {
        #[arg(long)]
        page: Option<i32>,
        #[arg(long)]
        page_size: Option<i32>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        device_type: Option<String>,
        #[arg(long)]
        status: Option<String>,
    },
    Get {
        device_id: String,
    },
    Create {
        name: String,
        #[arg(long = "type", default_value = "edge")]
        device_type: String,
        #[arg(long)]
        description: Option<String>,
        /// LAN address the platform should push firmware to, e.g. 192.168.1.20
        #[arg(long)]
        address: Option<String>,
    },
    Update {
        device_id: String,
        #[arg(long)]
        name: Option<String>,
        /// LAN address the platform should push firmware to, e.g. 192.168.1.20
        #[arg(long)]
        address: Option<String>,
        /// Serial number of the box (compared against the device before a push)
        #[arg(long)]
        sn: Option<String>,
        /// MAC address of the box (compared against the device before a push)
        #[arg(long)]
        mac: Option<String>,
    },
    Delete {
        device_id: String,
        /// Skip confirmation (required in non-interactive sessions)
        #[arg(short = 'y', long)]
        yes: bool,
    },
    Status {
        device_id: String,
        #[arg(long)]
        status: String,
    },
    /// Record a firmware version observed on a device (a measurement, not an
    /// operator edit — see `record_firmware_version`)
    ReportFirmware {
        device_id: String,
        #[arg(long)]
        version: String,
    },
}

impl DeviceCommands {
    pub async fn run(&self) -> Result<()> {
        let settings = Settings::new()?;
        let client = vt_client(&settings)?;
        let svc = "vt.service.v1.DeviceService";
        match self {
            DeviceCommands::List {
                page,
                page_size,
                name,
                device_type,
                status,
            } => {
                let r: serde_json::Value = client.unary_call(svc, "ListDevices", &serde_json::json!({ "page": page.unwrap_or(1), "pageSize": page_size.unwrap_or(20), "name": name, "type": device_type, "status": status })).await?;
                if crate::output::output_format() == crate::output::OutputFormat::Json {
                    crate::output::print_raw_json(&r["data"]);
                    return Ok(());
                }
                for d in r["data"].as_array().unwrap_or(&vec![]) {
                    println!(
                        "{} {} status={} address={} fw={}",
                        d["id"], d["name"], d["status"], d["address"], d["firmwareVersion"]
                    );
                }
            }
            DeviceCommands::Get { device_id } => {
                let r: serde_json::Value = client
                    .unary_call(
                        svc,
                        "GetDevice",
                        &serde_json::json!({ "deviceId": device_id }),
                    )
                    .await?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r["data"]).unwrap_or_default()
                );
            }
            DeviceCommands::Create {
                name,
                device_type,
                description,
                address,
            } => {
                let r: serde_json::Value = client.unary_call(svc, "CreateDevice", &serde_json::json!({ "name": name, "type": device_type, "description": description, "address": address })).await?;
                println!("created: {}", r["id"]);
            }
            DeviceCommands::Update {
                device_id,
                name,
                address,
                sn,
                mac,
            } => {
                let _: serde_json::Value = client
                    .unary_call(
                        svc,
                        "UpdateDevice",
                        &serde_json::json!({ "deviceId": device_id, "name": name, "address": address, "sn": sn, "mac": mac }),
                    )
                    .await?;
                println!("updated");
            }
            DeviceCommands::Delete { device_id, yes } => {
                crate::output::confirm_destructive(&format!("device '{device_id}'"), *yes)?;
                let _: serde_json::Value = client
                    .unary_call(
                        svc,
                        "DeleteDevice",
                        &serde_json::json!({ "deviceId": device_id }),
                    )
                    .await?;
                println!("deleted");
            }
            DeviceCommands::Status { device_id, status } => {
                let _: serde_json::Value = client
                    .unary_call(
                        svc,
                        "UpdateDeviceStatus",
                        &serde_json::json!({ "deviceIds": [device_id], "status": status }),
                    )
                    .await?;
                println!("status updated");
            }
            DeviceCommands::ReportFirmware { device_id, version } => {
                let _: serde_json::Value = client
                    .unary_call(
                        svc,
                        "ReportDeviceFirmware",
                        &serde_json::json!({ "deviceId": device_id, "firmwareVersion": version }),
                    )
                    .await?;
                println!("firmware version recorded");
            }
        }
        Ok(())
    }
}
