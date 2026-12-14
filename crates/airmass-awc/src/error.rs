//! Error types for the AWC payload adapter.

use alloc::string::String;

use airmass_core::AdvisoryGeometryError;
use thiserror::Error;

/// Failure while decoding or validating an AWC payload.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
#[non_exhaustive]
pub enum AwcError {
    /// Failed to parse JSON text or structure.
    #[error("AWC JSON error: {0}")]
    Json(String),
    /// Failed to parse raw METAR, TAF, or FD text.
    #[error("AWC {kind} parse error: {detail}")]
    Parse {
        /// Report product kind (`METAR`, `FD`, etc.).
        kind: &'static str,
        /// Human-readable reason.
        detail: String,
    },
    /// Advisory polygon, altitude, or validity bounds were rejected.
    #[error("AWC advisory geometry error: {0}")]
    Geometry(#[from] AdvisoryGeometryError),
    /// AWC payload lacked a required timestamp or polygon.
    #[error("AWC {kind} missing or invalid {field}")]
    InvalidProduct {
        /// Report product kind.
        kind: &'static str,
        /// Field name.
        field: &'static str,
    },
}
