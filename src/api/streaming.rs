//! Connect-rpc streaming transport for bidi RPCs (SubscribeStream, InferStream).
//! Uses the generated connectrpc client which natively supports bidi streaming.

use crate::api::{InferenceClient, VTClient};
use crate::error::{Result, VtCliError};
use crate::generated::vt::vt::service::v1::EventServiceClient;

/// The generated connectrpc client for the inference service, parameterized by
/// the [`connectrpc::client::HttpClient`] transport.
pub type InferenceServiceClient =
    crate::generated::inference::inference::InferenceServiceClient<connectrpc::client::HttpClient>;

/// Build a connectrpc HTTP transport for the given base URL, selecting a TLS
/// variant for `https://` and a plaintext transport for `http://`. This mirrors
/// the hand-rolled reqwest unary client, which transparently supports both.
pub(crate) fn build_transport(base_url: &str) -> Result<connectrpc::client::HttpClient> {
    if base_url.starts_with("https://") {
        let mut roots = connectrpc::rustls::RootCertStore::empty();
        for cert in rustls_native_certs::load_native_certs().certs {
            let _ = roots.add(cert);
        }
        let tls_config = connectrpc::rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(connectrpc::client::HttpClient::with_tls(
            std::sync::Arc::new(tls_config),
        ))
    } else if base_url.starts_with("http://") {
        Ok(connectrpc::client::HttpClient::plaintext())
    } else {
        Err(VtCliError::Api(format!(
            "unsupported base URL scheme: {}",
            base_url
        )))
    }
}

/// The generated connectrpc client for the stream service (SubscribeStream).
pub type StreamServiceClient =
    crate::generated::inference::inference::StreamServiceClient<connectrpc::client::HttpClient>;

/// The generated connectrpc client for the eval service (server streaming).
pub type EvalServiceClient =
    crate::generated::inference::inference::EvalServiceClient<connectrpc::client::HttpClient>;

/// The generated connectrpc client for the video understanding service (server streaming).
pub type VideoServiceClient =
    crate::generated::inference::inference::VideoUnderstandingServiceClient<
        connectrpc::client::HttpClient,
    >;

impl InferenceClient {
    /// Shared connectrpc client config for bidi calls (base URI + JSON + bearer token).
    fn bidi_config(&self) -> Result<connectrpc::client::ClientConfig> {
        let base_uri: http::Uri = self
            .base_url
            .parse()
            .map_err(|_| VtCliError::Api(format!("invalid base URL: {}", self.base_url)))?;
        let mut config = connectrpc::client::ClientConfig::new(base_uri).json();
        if let Some(token) = self.token.as_deref() {
            config = config.with_default_header("authorization", format!("Bearer {}", token));
        }
        Ok(config)
    }

    /// Build a connectrpc client for bidi streaming against the same base URL.
    /// Uses the Connect protocol with JSON encoding (matching the hand-rolled
    /// unary client) and attaches the bearer token as a default header.
    pub fn bidi_client(&self) -> Result<InferenceServiceClient> {
        let transport = build_transport(&self.base_url)?;
        let config = self.bidi_config()?;
        Ok(InferenceServiceClient::new(transport, config))
    }

    /// Build a connectrpc client for the stream service (SubscribeStream).
    /// Full-duplex bidi needs HTTP/2: force h2c over plaintext (the inference
    /// server auto-detects prior-knowledge h2); https keeps ALPN h2 via with_tls.
    pub fn stream_client(&self) -> Result<StreamServiceClient> {
        let transport = if self.base_url.starts_with("http://") {
            connectrpc::client::HttpClient::plaintext_http2_only()
        } else {
            build_transport(&self.base_url)?
        };
        let config = self.bidi_config()?;
        Ok(StreamServiceClient::new(transport, config))
    }

    /// Build a connectrpc client for the eval service (server streaming).
    /// Server streaming works over plain HTTP/1.1.
    pub fn eval_client(&self) -> Result<EvalServiceClient> {
        let transport = build_transport(&self.base_url)?;
        let config = self.bidi_config()?;
        Ok(EvalServiceClient::new(transport, config))
    }

    /// Build a connectrpc client for the video understanding service (server streaming).
    /// Server streaming works over plain HTTP/1.1.
    pub fn video_client(&self) -> Result<VideoServiceClient> {
        let transport = build_transport(&self.base_url)?;
        let config = self.bidi_config()?;
        Ok(VideoServiceClient::new(transport, config))
    }
}

/// The generated connectrpc client for the VT event service (server streaming).
pub type VtEventServiceClient = EventServiceClient<connectrpc::client::HttpClient>;

impl VTClient {
    /// Build a connectrpc client for server-streaming against the VT server.
    /// JSON codec + bearer token, same as the unary VTClient and the inference
    /// bidi config. Server streaming works over plain HTTP/1.1.
    pub fn event_client(&self) -> Result<VtEventServiceClient> {
        let transport = build_transport(self.base_url())?;
        let base_uri: http::Uri = self
            .base_url()
            .parse()
            .map_err(|_| VtCliError::Api(format!("invalid base URL: {}", self.base_url())))?;
        let mut config = connectrpc::client::ClientConfig::new(base_uri).json();
        if let Some(token) = self.token() {
            config = config.with_default_header("authorization", format!("Bearer {}", token));
        }
        Ok(VtEventServiceClient::new(transport, config))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_types_reexported() {
        fn assert_type<T>() {}
        assert_type::<crate::generated::AskVideoRequest>();
        assert_type::<crate::generated::AskVideoResponse>();
        assert_type::<crate::generated::AskVideoChunk>();
        assert_type::<crate::generated::SummarizeVideoRequest>();
        assert_type::<crate::generated::SummarizeVideoResponse>();
        assert_type::<crate::generated::MemoryQueryRequest>();
        assert_type::<crate::generated::MemoryQueryResponse>();
        assert_type::<crate::generated::MemoryEntryProto>();
        assert_type::<crate::generated::LoadFromVTServerRequest>();
        assert_type::<crate::generated::DownloadEvalFileRequest>();
        assert_type::<crate::generated::DownloadEvalAllRequest>();
        assert_type::<crate::generated::EvalFileChunk>();
        assert_type::<EvalServiceClient>();
        assert_type::<VideoServiceClient>();
    }
}
