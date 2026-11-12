//! Client configuration.

use std::time::Duration;

/// Connection settings for the RustForge gateway.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// Base URL of the gateway, for example `http://100.64.1.2:11434`.
    pub base_url: String,
    /// Bearer token matching `RF_API_TOKEN` on the server.
    pub api_token: Option<String>,
    /// Request timeout.
    pub timeout: Duration,
    /// Optional default model.
    pub model: Option<String>,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            base_url: "http://127.0.0.1:11434".to_string(),
            api_token: None,
            timeout: Duration::from_secs(600),
            model: None,
        }
    }
}

impl ClientConfig {
    /// Build the configuration from the environment.
    pub fn from_env() -> Self {
        let mut config = ClientConfig::default();
        if let Ok(url) = std::env::var("RF_SERVER_URL") {
            let url = url.trim().to_string();
            if !url.is_empty() {
                config.base_url = url;
            }
        }
        if let Ok(token) = std::env::var("RF_API_TOKEN") {
            let token = token.trim().to_string();
            if !token.is_empty() {
                config.api_token = Some(token);
            }
        }
        if let Ok(model) = std::env::var("RF_MODEL") {
            let model = model.trim().to_string();
            if !model.is_empty() {
                config.model = Some(model);
            }
        }
        config
    }

    /// Apply command line overrides.
    pub fn with_overrides(
        mut self,
        base_url: Option<String>,
        api_token: Option<String>,
        model: Option<String>,
    ) -> Self {
        if let Some(url) = base_url {
            let url = url.trim().to_string();
            if !url.is_empty() {
                self.base_url = url;
            }
        }
        if let Some(token) = api_token {
            let token = token.trim().to_string();
            if !token.is_empty() {
                self.api_token = Some(token);
            }
        }
        if let Some(model) = model {
            let model = model.trim().to_string();
            if !model.is_empty() {
                self.model = Some(model);
            }
        }
        self
    }

    /// Base URL without a trailing slash.
    pub fn normalised_base_url(&self) -> String {
        self.base_url.trim_end_matches('/').to_string()
    }
}
