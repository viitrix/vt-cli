# vt-cli

Command-line client for the VT machine-learning training platform. This
repository is the standalone home of the CLI; it is synced from the `cli/`
directory of the internal `vt_be` monorepo.

## Download

Prebuilt binaries are published on the [Releases](https://github.com/viitrix/vt-cli/releases) page:

| Platform | Asset |
| --- | --- |
| Linux x86_64 | `vt-cli-linux-x86_64.tar.gz` |
| Linux arm64 | `vt-cli-linux-arm64.tar.gz` |
| macOS x86_64 | `vt-cli-macos-x86_64.tar.gz` |
| macOS arm64 | `vt-cli-macos-arm64.tar.gz` |
| Windows x86_64 | `vt-cli-windows-x86_64.zip` |

Each asset ships with a matching `.sha256` file.

```bash
curl -fsSL https://github.com/viitrix/vt-cli/releases/latest/download/vt-cli-linux-x86_64.tar.gz | tar -xz
install -m 755 vt-cli ~/.local/bin/vt-cli
vt-cli --version
```

## Build from source

Requires Rust (stable) and `protoc`.

```bash
cargo build --release
target/release/vt-cli --version
```

## Layout

```
Cargo.toml            # package vt-cli
build.rs              # generates ConnectRPC clients
src/                  # CLI implementation
protos/vt/service/v1/ # VT server API protos (vendored from vt_be)
inference-proto/      # inference protos + crate
```

## CI

`.github/workflows/release.yml` builds five targets on every push to `main`
(artifacts) and publishes them as a GitHub Release on any `v*` tag:

| Runner | Target |
| --- | --- |
| ubuntu-latest | x86_64-unknown-linux-gnu |
| ubuntu-24.04-arm | aarch64-unknown-linux-gnu |
| macos-15-intel | x86_64-apple-darwin |
| macos-14 | aarch64-apple-darwin |
| windows-latest | x86_64-pc-windows-msvc |

To cut a release: `git tag v0.1.0 && git push origin v0.1.0`.

## License

Licensed under the Apache License, Version 2.0. See [LICENSE](LICENSE).
