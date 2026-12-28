use std::fmt;

pub const RATE_LIMIT_PREFIX: &str = "Spotify is rate limiting requests";

/// Typed errors returned by the backend boundary. The UI converts these to
/// user-facing strings through `Display`/`Into<String>` at the edge, while
/// internal retry and playback logic can inspect the variants directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendError {
    Auth(String),
    Config(String),
    Storage(String),
    Network(String),
    Api { status: u16, message: String },
    RateLimited { seconds: u64 },
    NotFound(String),
    InvalidInput(String),
    Local(String),
    Other(String),
}

pub type BackendResult<T> = Result<T, BackendError>;

impl BackendError {
    pub fn auth(message: impl Into<String>) -> Self {
        Self::Auth(message.into())
    }

    pub fn config(message: impl Into<String>) -> Self {
        Self::Config(message.into())
    }

    pub fn storage(message: impl Into<String>) -> Self {
        Self::Storage(message.into())
    }

    pub fn network(message: impl Into<String>) -> Self {
        Self::Network(message.into())
    }

    pub fn api(status: u16, message: impl Into<String>) -> Self {
        Self::Api {
            status,
            message: message.into(),
        }
    }

    pub fn rate_limited(seconds: u64) -> Self {
        Self::RateLimited { seconds }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound(message.into())
    }

    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::InvalidInput(message.into())
    }

    pub fn local(message: impl Into<String>) -> Self {
        Self::Local(message.into())
    }

    pub fn other(message: impl Into<String>) -> Self {
        Self::Other(message.into())
    }

    pub fn is_rate_limited(&self) -> bool {
        matches!(self, Self::RateLimited { .. })
    }

    pub fn is_restriction_violated(&self) -> bool {
        self.detail().contains("Restriction violated")
    }

    pub fn is_retryable_play(&self) -> bool {
        let message = self.detail();
        message.contains("No active device")
            || message.contains("Device not found")
            || message.contains("Restriction violated")
    }

    fn detail(&self) -> &str {
        match self {
            Self::Auth(message)
            | Self::Config(message)
            | Self::Storage(message)
            | Self::Network(message)
            | Self::NotFound(message)
            | Self::InvalidInput(message)
            | Self::Local(message)
            | Self::Other(message) => message,
            Self::Api { message, .. } => message,
            Self::RateLimited { .. } => "",
        }
    }
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auth(message)
            | Self::Config(message)
            | Self::Storage(message)
            | Self::Network(message)
            | Self::NotFound(message)
            | Self::InvalidInput(message)
            | Self::Local(message)
            | Self::Other(message) => f.write_str(message),
            Self::Api { status, message } => {
                write!(f, "Spotify API error ({status}): {message}")
            }
            Self::RateLimited { seconds } => {
                write!(f, "{RATE_LIMIT_PREFIX} — retrying in {seconds}s.")
            }
        }
    }
}

impl std::error::Error for BackendError {}

impl From<BackendError> for String {
    fn from(error: BackendError) -> Self {
        error.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_classifies_backend_errors() {
        let api = BackendError::api(403, "Restriction violated");
        assert_eq!(
            api.to_string(),
            "Spotify API error (403): Restriction violated"
        );
        assert!(api.is_restriction_violated());
        assert!(api.is_retryable_play());
        assert!(!api.is_rate_limited());

        let rate = BackendError::rate_limited(12);
        assert_eq!(
            rate.to_string(),
            "Spotify is rate limiting requests — retrying in 12s."
        );
        assert!(rate.is_rate_limited());
        assert!(!rate.is_retryable_play());

        let network = BackendError::network("Network error: timeout");
        assert!(!network.is_retryable_play());
        assert_eq!(String::from(api), "Spotify API error (403): Restriction violated");
    }

    #[test]
    fn retryable_play_errors_cover_missing_devices() {
        assert!(BackendError::api(404, "No active device").is_retryable_play());
        assert!(BackendError::api(404, "Device not found").is_retryable_play());
        assert!(!BackendError::api(400, "Malformed request").is_retryable_play());
    }
}
