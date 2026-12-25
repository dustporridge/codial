use std::fmt;

pub type Result<T, E = CodialError> = std::result::Result<T, E>;

/// HTTP/protocol semantic category for a `CodialError`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    NotFound,
    InvalidInput,
    Conflict,
    ReadOnly,
    Internal,
}

/// Structured domain error mapped to HTTP/MCP status codes at protocol boundaries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodialError {
    NotFound(String),
    InvalidInput(String),
    Conflict(String),
    ReadOnly(String),
    Internal(String),
    /// Backward-compatible structured error carrying a stable i18n error code and key/value args.
    Coded {
        kind: ErrorKind,
        code: &'static str,
        args: Vec<(String, String)>,
        message: String,
    },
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

    /// Attach a stable i18n error code and template arguments while preserving the fallback message.
    pub fn with_code(
        self,
        code: &'static str,
        args: impl IntoIterator<Item = (&'static str, String)>,
    ) -> Self {
        let kind = self.kind();
        let message = self.into_message();
        Self::Coded {
            kind,
            code,
            args: args
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
            message,
        }
    }

    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::NotFound(_) => ErrorKind::NotFound,
            Self::InvalidInput(_) => ErrorKind::InvalidInput,
            Self::Conflict(_) => ErrorKind::Conflict,
            Self::ReadOnly(_) => ErrorKind::ReadOnly,
            Self::Internal(_) => ErrorKind::Internal,
            Self::Coded { kind, .. } => *kind,
        }
    }

    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Coded { code, .. } => Some(code),
            _ => None,
        }
    }

    pub fn args(&self) -> &[(String, String)] {
        match self {
            Self::Coded { args, .. } => args,
            _ => &[],
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::NotFound(m)
            | Self::InvalidInput(m)
            | Self::Conflict(m)
            | Self::ReadOnly(m)
            | Self::Internal(m)
            | Self::Coded { message: m, .. } => m,
        }
    }

    fn into_message(self) -> String {
        match self {
            Self::NotFound(m)
            | Self::InvalidInput(m)
            | Self::Conflict(m)
            | Self::ReadOnly(m)
            | Self::Internal(m)
            | Self::Coded { message: m, .. } => m,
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
    use super::{CodialError, ErrorKind};

    #[test]
    fn displays_inner_message() {
        let err = CodialError::not_found("unit not found");
        assert_eq!(err.to_string(), "unit not found");
        assert_eq!(err.message(), "unit not found");
        assert_eq!(err.kind(), ErrorKind::NotFound);
        assert_eq!(err.code(), None);
    }

    #[test]
    fn attaches_structured_code_and_args() {
        let err = CodialError::not_found("workspace dir missing")
            .with_code("workspace.directory_not_found", [("path", "D:/demo".into())]);
        assert_eq!(err.kind(), ErrorKind::NotFound);
        assert_eq!(err.code(), Some("workspace.directory_not_found"));
        assert_eq!(err.args(), &[("path".to_string(), "D:/demo".to_string())]);
        assert_eq!(err.message(), "workspace dir missing");
    }
}
