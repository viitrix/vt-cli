//! Build script for VT CLI.
//!
//! Generates ConnectRPC clients for:
//! - Inference server (from inference-proto)
//! - VT Server API (from protos/vt/service/v1/)

fn main() -> Result<(), Box<dyn std::error::Error>> {
    generate_connectrpc_client()?;
    generate_vt_connectrpc_client()?;
    Ok(())
}

/// Generate ConnectRPC client for inference server
fn generate_connectrpc_client() -> Result<(), Box<dyn std::error::Error>> {
    let proto_path = "inference-proto/proto/inference.proto";

    println!("cargo:rerun-if-changed={}", proto_path);

    // Check if proto exists
    if std::fs::File::open(proto_path).is_err() {
        println!("cargo:warning=Inference proto not found, skipping generation");
        return Ok(());
    }

    connectrpc_build::Config::new()
        .files(&[proto_path])
        .includes(&["inference-proto/proto/"])
        .include_file("_connectrpc_inference.rs")
        .compile()?;

    println!("cargo:warning=Generated ConnectRPC client for inference server");
    Ok(())
}

/// Generate ConnectRPC client for VT server API
fn generate_vt_connectrpc_client() -> Result<(), Box<dyn std::error::Error>> {
    let proto_dir = "protos/vt/service/v1/";
    let proto_files = [
        "auth.proto",
        "common.proto",
        "dataset.proto",
        "device.proto",
        "event.proto",
        "labeling.proto",
        "metrics.proto",
        "model.proto",
        "pipeline.proto",
        "preprocessing.proto",
        "training.proto",
        "upload.proto",
    ];

    // Print cargo:rerun-if-changed for each proto file
    for proto_file in &proto_files {
        let proto_path = format!("{}{}", proto_dir, proto_file);
        println!("cargo:rerun-if-changed={}", proto_path);

        // Check if proto exists
        if std::fs::File::open(&proto_path).is_err() {
            println!(
                "cargo:warning=VT proto {} not found, skipping generation",
                proto_file
            );
            return Ok(());
        }
    }

    let proto_paths: Vec<String> = proto_files
        .iter()
        .map(|f| format!("{}{}", proto_dir, f))
        .collect();

    connectrpc_build::Config::new()
        .files(
            &proto_paths
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<&str>>(),
        )
        .includes(&["protos/"])
        .include_file("_connectrpc_vt.rs")
        .compile()?;

    println!("cargo:warning=Generated ConnectRPC client for VT server API");
    Ok(())
}
