use std::fmt;

pub type Result<T, E = CodialError> = std::result::Result<T, E>;

/// Structured domain error mapped to HTTP/MCP status codes at protocol boundaries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodialError {
    NotFound(String),
    InvalidInput(String),
    Conflict(String),
    ReadOnly(String),
    Internal(String),
}

impl CodialError {
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::NotFound(msg.into())
    }

    pub fn invalid_input(msg: impl Into<String>) -> Self {
        Self::InvalidInput(msg.into())
    }

    pub fn conflict(msg: impl Into<String>) -> Self {
        Self::Conflict(msg.into())
    }

    pub fn read_only(msg: impl Into<String>) -> Self {
        Self::ReadOnly(msg.into())
    }

    pub fn internal(msg: impl Into<String>) -> Self {
        Self::Internal(msg.into())
    }

    pub fn message(&self) -> &str {
        match self {
            Self::NotFound(m)
            | Self::InvalidInput(m)
            | Self::Conflict(m)
            | Self::ReadOnly(m)
            | Self::Internal(m) => m,
        }
    }
}

impl fmt::Display for CodialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for CodialError {}

#[cfg(test)]
mod tests {
    use super::CodialError;

    #[test]
    fn displays_inner_message() {
        let err = CodialError::not_found("unit not found");
        assert_eq!(err.to_string(), "unit not found");
        assert_eq!(err.message(), "unit not found");
    }
}
