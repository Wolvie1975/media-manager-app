use thiserror::Error;

/// Errors returned by Plex account, client, and admin operations.
#[derive(Debug, Error)]
pub enum PlexError {
    /// Token missing or rejected: the UI shows a Reconnect state.
    #[error("not signed in or sign-in expired")]
    Unauthorized,
    #[error("server not configured")]
    NotConfigured,
    #[error("not found on the server")]
    NotFound,
    #[error("server unreachable: {0}")]
    Unreachable(String),
    #[error("{0}")]
    Protocol(String),
}

impl PlexError {
    /// Map a non-success HTTP status to a [`PlexError`].
    pub fn from_status(status: reqwest::StatusCode, context: &str) -> Self {
        match status.as_u16() {
            401 | 403 => Self::Unauthorized,
            404 => Self::NotFound,
            _ => Self::Protocol(format!("{context}: HTTP {status}")),
        }
    }
}

impl From<reqwest::Error> for PlexError {
    fn from(e: reqwest::Error) -> Self {
        if let Some(status) = e.status() {
            Self::from_status(status, "request failed")
        } else if e.is_decode() {
            Self::Protocol(format!("unexpected response: {e}"))
        } else {
            Self::Unreachable(e.to_string())
        }
    }
}

pub type Result<T> = std::result::Result<T, PlexError>;
