use serde::Serialize;

/// What the UI should offer next, not where the failure came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The link is malformed or not something we recognise.
    BadLink,
    /// The service will not give us audio; the user can attach their own file.
    Attach,
    Network,
    Audio,
    Internal,
}

#[derive(Debug, Clone, Serialize)]
pub struct Error {
    pub kind: Kind,
    pub message: String,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
    pub fn attach(message: impl Into<String>) -> Self {
        Self::new(Kind::Attach, message)
    }
    pub fn audio(message: impl Into<String>) -> Self {
        Self::new(Kind::Audio, message)
    }
    pub fn internal(message: impl std::fmt::Display) -> Self {
        Self::new(Kind::Internal, message.to_string())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::internal(e)
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        let message = if e.is_timeout() {
            "The connection timed out. Try again.".to_string()
        } else if e.is_connect() {
            "Couldn’t connect. Check your internet connection.".to_string()
        } else if let Some(status) = e.status() {
            format!("The server answered with {}.", status.as_u16())
        } else {
            "The server sent something unexpected.".to_string()
        };
        Self::new(Kind::Network, message)
    }
}
