//! Error type shared by the library, the CLI and the desktop app.

use std::fmt;
use std::io;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Usage(String),
    NotFound(String),
    Invalid(String),
    Unsupported(String),
    ToolMissing(String),
    Crawl(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Error::Io(_) => "io_error",
            Error::Usage(_) => "usage_error",
            Error::NotFound(_) => "not_found",
            Error::Invalid(_) => "invalid_archive",
            Error::Unsupported(_) => "unsupported",
            Error::ToolMissing(_) => "tool_missing",
            Error::Crawl(_) => "crawl_failed",
        }
    }

    pub fn exit_code(&self) -> i32 {
        match self {
            Error::Io(_) => 1,
            Error::Usage(_) => 2,
            Error::NotFound(_) => 3,
            Error::Invalid(_) => 4,
            Error::Unsupported(_) => 5,
            Error::ToolMissing(_) => 6,
            Error::Crawl(_) => 7,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{}", e),
            Error::Usage(m) => write!(f, "{}", m),
            Error::NotFound(m) => write!(f, "{}", m),
            Error::Invalid(m) => write!(f, "{}", m),
            Error::Unsupported(m) => write!(f, "{}", m),
            Error::ToolMissing(m) => write!(f, "{}", m),
            Error::Crawl(m) => write!(f, "{}", m),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(value: io::Error) -> Self {
        if value.kind() == io::ErrorKind::NotFound {
            Error::NotFound(value.to_string())
        } else {
            Error::Io(value)
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(value: serde_json::Error) -> Self {
        Error::Invalid(format!("json error: {}", value))
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(value: zip::result::ZipError) -> Self {
        Error::Invalid(format!("zip error: {}", value))
    }
}
