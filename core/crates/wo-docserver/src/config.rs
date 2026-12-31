// wo-docserver configuration — loaded from environment variables.

use std::env;

/// Document server configuration.
#[derive(Debug, Clone)]
pub struct DocServerConfig {
    /// Bind host (env: DOCSERVER_HOST, default: "0.0.0.0").
    pub host: String,
    /// Bind port (env: DOCSERVER_PORT, default: 80).
    pub port: u16,
    /// JWT secret for token validation (env: JWT_SECRET, required).
    pub jwt_secret: String,
    /// WOPI host URL to proxy requests to (env: WOPI_HOST_URL, default: "http://ocis:9200").
    pub wopi_host_url: String,
    /// Public URL exposed to the browser (env: DOCSERVER_PUBLIC_URL).
    /// Used in the WOPI discovery XML so the OpenCloud Web UI frames
    /// the correct origin (must be in the OCIS CSP frame-src allowlist).
    pub public_url: String,
    /// Directory containing the React editor UI build (env: EDITOR_UI_DIR, default: "./editor-ui").
    pub editor_ui_dir: String,
    /// Local data directory (env: DOCSERVER_DATA_DIR, default: "./data").
    pub data_dir: String,
    /// WOPI token validation mode (env: WOPI_TOKEN_MODE, default: "jwt").
    /// "jwt" = validate access_token as JWT before proxying.
    /// "passthrough" = forward token directly to the WOPI host (for OCIS Reva tokens).
    pub wopi_token_mode: String,
    /// Accept self-signed TLS certificates when connecting to the WOPI host (env: WOPI_INSECURE, default: false).
    pub wopi_insecure: bool,
    /// Enforce cloud auth on `/api/*` routes (env: DOCSERVER_AUTH_ENABLED, default: false).
    /// When false (default, local / same-network trust) the auth gate is disabled.
    pub auth_enabled: bool,
    /// Shared API token accepted on `/api/*` routes (env: DOCSERVER_API_TOKEN).
    /// Callers present it as `Authorization: Bearer <token>`, `X-API-Key: <token>`
    /// or `?access_token=<token>`. Empty = no token enforced (dev/trusted-network).
    pub api_token: String,
}

impl DocServerConfig {
    /// Load configuration from environment variables.
    ///
    /// Panics if `JWT_SECRET` is not set.
    pub fn from_env() -> Self {
        Self {
            // HOST/PORT are the generic spellings the local-dev invocations
            // (and the gates' docserver legs, e.g. cz5-visio-export.sh) use;
            // the DOCSERVER_* names keep precedence.
            host: env::var("DOCSERVER_HOST")
                .or_else(|_| env::var("HOST"))
                .unwrap_or_else(|_| "0.0.0.0".into()),
            port: env::var("DOCSERVER_PORT")
                .ok()
                .and_then(|p| p.parse().ok())
                .or_else(|| env::var("PORT").ok().and_then(|p| p.parse().ok()))
                .unwrap_or(80),
            jwt_secret: env::var("JWT_SECRET")
                .expect("JWT_SECRET environment variable is required"),
            wopi_host_url: env::var("WOPI_HOST")
                .or_else(|_| env::var("WOPI_HOST_URL"))
                .unwrap_or_else(|_| "http://ocis:9200".into()),
            public_url: env::var("DOCSERVER_PUBLIC_URL")
                .or_else(|_| env::var("PUBLIC_URL"))
                .unwrap_or_else(|_| "http://localhost:8080".into()),
            editor_ui_dir: env::var("EDITOR_UI_DIR").unwrap_or_else(|_| "./editor-ui".into()),
            data_dir: env::var("DOCSERVER_DATA_DIR").unwrap_or_else(|_| "./data".into()),
            wopi_token_mode: env::var("WOPI_TOKEN_MODE")
                .or_else(|_| env::var("DOCSERVER_WOPI_TOKEN_MODE"))
                .unwrap_or_else(|_| "jwt".into()),
            wopi_insecure: env::var("WOPI_INSECURE")
                .map(|v| v == "true" || v == "1")
                .unwrap_or(false),
            auth_enabled: env::var("DOCSERVER_AUTH_ENABLED")
                .map(|v| v == "true" || v == "1")
                .unwrap_or(false),
            api_token: env::var("DOCSERVER_API_TOKEN").unwrap_or_default(),
        }
    }

    /// Returns the full bind address string (e.g. "0.0.0.0:80").
    pub fn bind_addr(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    pub fn is_passthrough_mode(&self) -> bool {
        self.wopi_token_mode == "passthrough"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    #[test]
    #[serial]
    fn test_config_from_env_defaults() {
        // Hermetic: the assertions below verify DEFAULTS, so clear every
        // config-relevant var that might leak in from the ambient shell
        // (e.g. a compose/Docker env exporting WOPI_HOST_URL).
        for var in [
            "DOCSERVER_HOST",
            "DOCSERVER_PORT",
            "PORT",
            "HOST",
            "WOPI_HOST",
            "WOPI_HOST_URL",
            "DOCSERVER_PUBLIC_URL",
            "PUBLIC_URL",
            "EDITOR_UI_DIR",
            "DOCSERVER_DATA_DIR",
            "WOPI_TOKEN_MODE",
            "DOCSERVER_WOPI_TOKEN_MODE",
            "WOPI_INSECURE",
            "DOCSERVER_AUTH_ENABLED",
            "DOCSERVER_API_TOKEN",
        ] {
            env::remove_var(var);
        }
        env::set_var("DOCSERVER_PORT", "80");
        env::set_var("JWT_SECRET", "test-secret-for-unit-tests");
        let config = DocServerConfig::from_env();
        assert_eq!(config.host, "0.0.0.0");
        assert_eq!(config.port, 80);
        assert_eq!(config.jwt_secret, "test-secret-for-unit-tests");
        assert_eq!(config.wopi_host_url, "http://ocis:9200");
        assert_eq!(config.editor_ui_dir, "./editor-ui");
        assert_eq!(config.data_dir, "./data");
        assert_eq!(config.bind_addr(), "0.0.0.0:80");
        assert!(!config.auth_enabled, "cloud auth must default to disabled");
        assert_eq!(config.api_token, "", "no api token by default");
    }

    #[test]
    #[serial]
    fn test_config_custom_port() {
        env::set_var("JWT_SECRET", "test-secret");
        env::set_var("DOCSERVER_PORT", "9090");
        let config = DocServerConfig::from_env();
        assert_eq!(config.port, 9090);
        assert_eq!(config.bind_addr(), "0.0.0.0:9090");
        // Clean up
        env::remove_var("DOCSERVER_PORT");
    }

    /// The generic HOST/PORT spellings the local-dev invocations and the
    /// gates' docserver legs use: DOCSERVER_* keeps precedence, plain
    /// HOST/PORT are the fallback.
    #[test]
    #[serial]
    fn test_config_generic_host_port_fallback() {
        for var in ["DOCSERVER_HOST", "DOCSERVER_PORT", "HOST", "PORT"] {
            env::remove_var(var);
        }
        env::set_var("JWT_SECRET", "test-secret");
        env::set_var("HOST", "127.0.0.1");
        env::set_var("PORT", "8991");
        let config = DocServerConfig::from_env();
        assert_eq!(config.bind_addr(), "127.0.0.1:8991");
        // Precedence: the DOCSERVER_* names win over the generic ones.
        env::set_var("DOCSERVER_PORT", "8992");
        env::set_var("DOCSERVER_HOST", "0.0.0.0");
        let config = DocServerConfig::from_env();
        assert_eq!(config.bind_addr(), "0.0.0.0:8992");
        for var in ["DOCSERVER_HOST", "DOCSERVER_PORT", "HOST", "PORT"] {
            env::remove_var(var);
        }
    }

    #[test]
    #[serial]
    #[should_panic(expected = "JWT_SECRET environment variable is required")]
    fn test_config_missing_jwt_secret() {
        env::remove_var("JWT_SECRET");
        let _ = DocServerConfig::from_env();
    }
}
