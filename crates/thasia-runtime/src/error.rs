use crate::conversion::ConvertError;
use crate::state::StateError;
use std::sync::PoisonError;
use thasia_core::prelude::ThasiaError;
use thasia_source::SourceError;
use thiserror::Error;

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Clone, Error)]
pub enum AppError {
    #[error("{message}")]
    Core {
        code: String,
        message: String,
        severity: ErrorSeverity,
        causes: Vec<String>,
    },
    #[error("{message}")]
    Convert {
        code: String,
        message: String,
        severity: ErrorSeverity,
        causes: Vec<String>,
    },
    #[error("{message}")]
    Source {
        code: String,
        message: String,
        severity: ErrorSeverity,
        causes: Vec<String>,
    },
    #[error("I/O error: {message}")]
    Io { message: String },
    #[error("JSON error: {message}")]
    Json { message: String },
    #[error("Semaphore error: {message}")]
    Semaphore { message: String },
    #[error("Task error: {message}")]
    Task { message: String },
    #[error("State lock failed: {message}")]
    StateLock { message: String },
    #[error("Suwayomi-Server is not installed")]
    SuwayomiNotInstalled,
    #[error("Suwayomi-Server is not running")]
    SuwayomiNotRunning,
    #[error("Suwayomi-Server is still starting")]
    SuwayomiStarting,
    #[error("Suwayomi-Server is not running: {message}")]
    SuwayomiRuntime { message: String },
    #[error("Suwayomi-Server is not ready")]
    SuwayomiNotReady,
    #[error("Cancelled")]
    Cancelled,
    #[error("{message}")]
    Message { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorSeverity {
    Warning,
    Recoverable,
    Fatal,
}

impl AppError {
    /// Severity used by the UI to pick an alert style.
    pub fn severity(&self) -> ErrorSeverity {
        match self {
            Self::Core { severity, .. }
            | Self::Convert { severity, .. }
            | Self::Source { severity, .. } => *severity,
            Self::Cancelled => ErrorSeverity::Recoverable,
            _ => ErrorSeverity::Fatal,
        }
    }
}

impl From<ThasiaError> for AppError {
    fn from(error: ThasiaError) -> Self {
        Self::Core {
            code: core_error_code(&error).to_string(),
            message: error.to_string(),
            severity: core_error_severity(&error),
            causes: error_causes(&error),
        }
    }
}

impl From<ConvertError> for AppError {
    fn from(error: ConvertError) -> Self {
        Self::Convert {
            code: error.code().to_string(),
            message: error.to_string(),
            severity: error.severity(),
            causes: error_causes(&error),
        }
    }
}

impl From<SourceError> for AppError {
    fn from(error: SourceError) -> Self {
        let code = match &error {
            SourceError::Io(_) => "thasia::source::io",
            SourceError::Join(_) => "thasia::source::task",
            SourceError::Http(_) => "thasia::source::http",
            SourceError::Json(_) => "thasia::source::json",
            SourceError::Zip(_) => "thasia::source::zip",
            SourceError::WalkDir(_) => "thasia::source::walk_dir",
            SourceError::Archive(_) => "thasia::source::archive",
            SourceError::Cancelled => return Self::Cancelled,
            SourceError::RateLimited => "thasia::source::rate_limited",
            SourceError::Unavailable(_) => "thasia::source::unavailable",
            SourceError::ServerUnreachable => "thasia::source::server_unreachable",
            SourceError::Suwayomi(_) => "thasia::source::suwayomi",
        };
        Self::Source {
            code: code.to_string(),
            message: error.to_string(),
            severity: ErrorSeverity::Recoverable,
            causes: error_causes(&error),
        }
    }
}

impl From<StateError> for AppError {
    fn from(error: StateError) -> Self {
        match error {
            StateError::Io(error) => error.into(),
            StateError::Json(error) => error.into(),
            StateError::Core(error) => error.into(),
            StateError::Source(error) => error.into(),
            StateError::Join(error) => error.into(),
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self::Io {
            message: error.to_string(),
        }
    }
}

impl From<serde_json::Error> for AppError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json {
            message: error.to_string(),
        }
    }
}

impl From<tokio::sync::AcquireError> for AppError {
    fn from(error: tokio::sync::AcquireError) -> Self {
        Self::Semaphore {
            message: error.to_string(),
        }
    }
}

impl From<tokio::task::JoinError> for AppError {
    fn from(error: tokio::task::JoinError) -> Self {
        Self::Task {
            message: error.to_string(),
        }
    }
}

impl<T> From<PoisonError<T>> for AppError {
    fn from(error: PoisonError<T>) -> Self {
        Self::StateLock {
            message: error.to_string(),
        }
    }
}

fn core_error_code(error: &ThasiaError) -> &'static str {
    match error {
        ThasiaError::ItemProcessFailed { .. } => "thasia::item::process_failed",
        ThasiaError::VolumeSkipped { .. } => "thasia::volume::skipped",
        ThasiaError::UnresolvedPath { .. } => "thasia::parse::unresolved",
        ThasiaError::EmptyFilename => "thasia::filename::empty",
        ThasiaError::InvalidFilenameComponent { .. } => "thasia::filename::invalid_component",
        ThasiaError::FilenameTrailingDotOrSpace { .. } => "thasia::filename::trailing_dot_or_space",
        ThasiaError::UnsafeFilenameCharacter { .. } => "thasia::filename::unsafe_character",
        ThasiaError::WindowsReservedFilename { .. } => "thasia::filename::windows_reserved",
        ThasiaError::Fatal(_) => "thasia::fatal::pipeline_aborted",
        ThasiaError::Discovery(_) => "thasia::discovery",
        ThasiaError::Io(_) => "thasia::io",
    }
}

fn core_error_severity(error: &ThasiaError) -> ErrorSeverity {
    match error {
        ThasiaError::ItemProcessFailed { .. } => ErrorSeverity::Warning,
        ThasiaError::VolumeSkipped { .. }
        | ThasiaError::UnresolvedPath { .. }
        | ThasiaError::EmptyFilename
        | ThasiaError::InvalidFilenameComponent { .. }
        | ThasiaError::FilenameTrailingDotOrSpace { .. }
        | ThasiaError::UnsafeFilenameCharacter { .. }
        | ThasiaError::WindowsReservedFilename { .. } => ErrorSeverity::Recoverable,
        _ => ErrorSeverity::Fatal,
    }
}

fn error_causes(error: &dyn std::error::Error) -> Vec<String> {
    std::iter::successors(error.source(), |source| source.source())
        .map(ToString::to_string)
        .collect()
}
