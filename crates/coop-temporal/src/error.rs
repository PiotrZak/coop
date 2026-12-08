//! Crate-wide errors — one type for adapters, domain, and Temporal activities.
//!
//! Call sites return [`Result`]; activities use [`.or_activity()`](IntoActivityResult)
//! so retryable vs permanent is decided here, not per function.

use std::fmt;

use temporalio_sdk::activities::ActivityError;
use temporalio_sdk::ApplicationFailure;

/// Process / Coop integration failure.
#[derive(Debug)]
pub enum Error {
    /// Invalid or incomplete fleet roster (permanent).
    Fleet { fleet_id: String, message: String },
    /// HTTP transport or non-2xx from Coop.
    Http(reqwest::Error),
    /// JSON-RPC `error` from Coop `/a2a`.
    A2a { skill: String, message: String },
    /// Sequence returned hop `status: error` (usually transient upstream).
    Hop { details: String },
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn fleet(fleet_id: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Fleet {
            fleet_id: fleet_id.into(),
            message: message.into(),
        }
    }

    pub fn a2a(skill: impl Into<String>, message: impl Into<String>) -> Self {
        Self::A2a {
            skill: skill.into(),
            message: message.into(),
        }
    }

    pub fn hop(details: impl Into<String>) -> Self {
        Self::Hop {
            details: details.into(),
        }
    }

    /// Kind string for Temporal ApplicationFailure `type`.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Fleet { .. } => "FleetError",
            Self::Http(_) => "HttpError",
            Self::A2a { .. } => "A2aError",
            Self::Hop { .. } => "HopError",
        }
    }

    /// Permanent → do not retry activity; transient → Temporal retries.
    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Fleet { .. } => false,
            Self::Hop { .. } | Self::A2a { .. } => true,
            Self::Http(e) => match e.status().map(|s| s.as_u16()) {
                Some(429) | Some(408) => true,
                Some(code) if (400..500).contains(&code) => false,
                _ => true, // network / 5xx / no status
            },
        }
    }

    /// Map to Temporal activity failure (retry policy lives here, not in each activity).
    pub fn into_activity_error(self) -> ActivityError {
        let type_name = self.type_name().to_string();
        let failure = if self.is_retryable() {
            ApplicationFailure::builder(self)
                .type_name(type_name)
                .build()
        } else {
            ApplicationFailure::builder(self)
                .type_name(type_name)
                .non_retryable(true)
                .build()
        };
        ActivityError::application(failure)
    }
}

/// Activity return helper: `coop_call().await.or_activity()?`
pub trait IntoActivityResult<T> {
    fn or_activity(self) -> std::result::Result<T, ActivityError>;
}

impl<T> IntoActivityResult<T> for Result<T> {
    fn or_activity(self) -> std::result::Result<T, ActivityError> {
        self.map_err(Error::into_activity_error)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fleet { fleet_id, message } => write!(f, "fleet `{fleet_id}`: {message}"),
            Self::Http(e) => write!(f, "coop http: {e}"),
            Self::A2a { skill, message } => write!(f, "coop a2a `{skill}`: {message}"),
            Self::Hop { details } => write!(f, "sequence hop error(s): {details}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Http(e) => Some(e),
            _ => None,
        }
    }
}

impl From<reqwest::Error> for Error {
    fn from(value: reqwest::Error) -> Self {
        Self::Http(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fleet_not_retryable_hop_is() {
        assert!(!Error::fleet("x", "bad").is_retryable());
        assert!(Error::hop("contract.draft:2").is_retryable());
        assert!(Error::a2a("procurement.sequence", "upstream").is_retryable());
    }
}
