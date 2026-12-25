//! Error types for R serde serialization/deserialization.
//!
//! Provides [`RSerdeError`] which implements both `serde::ser::Error` and
//! `serde::de::Error`, bridging serde's error model with R's error handling.

use std::fmt;

use crate::condition::RConditionData;
use crate::from_r::BATCHED_ERROR_CAP;

/// The class of the R error an [`RSerdeError`] raises, before the
/// `rust_error` classes: a failed [`AsSerialize`](super::AsSerialize) return,
/// a `Result<T, RSerdeError>` return, an argument whose conversion fails with
/// one.
pub const SERDE_ERROR_CLASS: &str = "miniextendr_serde_error";

/// Error type for R serialization/deserialization.
///
/// This error type implements both `serde::ser::Error` and `serde::de::Error`,
/// allowing it to be used in both serialization and deserialization contexts.
///
/// It implements [`RConditionData`]: where it reaches R, it is an error of
/// class [`SERDE_ERROR_CLASS`] whose message is its `Display` text.
#[derive(Debug, Clone)]
pub enum RSerdeError {
    /// Generic message error (from serde's `Error::custom`).
    Message(String),

    /// Type mismatch during deserialization.
    TypeMismatch {
        /// The expected Rust type.
        expected: &'static str,
        /// The actual R type encountered.
        actual: String,
    },

    /// Missing field in struct deserialization.
    MissingField(String),

    /// Invalid enum variant during deserialization.
    InvalidVariant {
        /// The variant name that was found.
        variant: String,
        /// The expected variant names.
        expected: Vec<&'static str>,
    },

    /// Names that occur more than once in a list read as a map, which could
    /// keep only one of their elements. Each name is here once; the message
    /// shows the first ten.
    DuplicateNames(Vec<String>),

    /// Length mismatch (e.g., tuple deserialization).
    LengthMismatch {
        /// Expected length.
        expected: usize,
        /// Actual length.
        actual: usize,
    },

    /// NA value encountered where not allowed.
    UnexpectedNa,

    /// Value overflow during numeric conversion.
    Overflow {
        /// The source type name.
        from: &'static str,
        /// The target type name.
        to: &'static str,
    },

    /// An R number that is not a value of the integer type asked for: it has a
    /// fraction, is `NaN` or infinite, or is outside the type's range.
    NotInteger {
        /// The R number.
        value: f64,
        /// The integer type.
        to: &'static str,
        /// The number's position, counted from one, in a vector of more than
        /// one element.
        element: Option<usize>,
    },

    /// Invalid UTF-8 in R string.
    InvalidUtf8,

    /// Key was not a string (required for R named lists).
    NonStringKey,

    /// Unsupported R type for deserialization.
    UnsupportedType {
        /// The R SEXPTYPE code.
        sexptype: i32,
    },
}

impl RSerdeError {
    /// An R string the deserializer cannot read as text: one marked as bytes,
    /// or one that is not valid UTF-8 (the refusal of
    /// [`try_charsxp_to_str`](crate::from_r::try_charsxp_to_str)).
    pub(crate) fn not_text(error: crate::from_r::SexpError) -> Self {
        RSerdeError::Message(format!(
            "cannot read an R string as text: {}",
            error.r_reason(false)
        ))
    }
}

impl serde::ser::Error for RSerdeError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        RSerdeError::Message(msg.to_string())
    }
}

impl serde::de::Error for RSerdeError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        RSerdeError::Message(msg.to_string())
    }
}

impl fmt::Display for RSerdeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RSerdeError::Message(msg) => write!(f, "{}", msg),
            RSerdeError::TypeMismatch { expected, actual } => {
                write!(f, "type mismatch: expected {}, got {}", expected, actual)
            }
            RSerdeError::MissingField(field) => {
                write!(f, "missing field: {}", field)
            }
            RSerdeError::InvalidVariant { variant, expected } => {
                write!(
                    f,
                    "invalid variant '{}', expected one of: {}",
                    variant,
                    expected.join(", ")
                )
            }
            RSerdeError::DuplicateNames(names) => {
                let listed = &names[..names.len().min(BATCHED_ERROR_CAP)];
                let s = if names.len() == 1 { "" } else { "s" };
                write!(f, "duplicate name{s} '{}'", listed.join("', '"))?;
                if names.len() > listed.len() {
                    write!(f, "; and {} more", names.len() - listed.len())?;
                }
                Ok(())
            }
            RSerdeError::LengthMismatch { expected, actual } => {
                write!(f, "length mismatch: expected {}, got {}", expected, actual)
            }
            RSerdeError::UnexpectedNa => {
                write!(f, "unexpected NA value")
            }
            RSerdeError::Overflow { from, to } => {
                write!(f, "overflow converting {} to {}", from, to)
            }
            RSerdeError::NotInteger { value, to, element } => {
                if value.fract() == 0.0 && value.abs() < 1e15 {
                    write!(f, "{value} is out of range for {to}")?;
                } else if value.fract() == 0.0 {
                    // Shortest exponent form: `1e300`, not 301 digits.
                    write!(f, "{value:e} is out of range for {to}")?;
                } else if value.is_infinite() {
                    let sign = if *value < 0.0 { "-" } else { "" };
                    write!(f, "{sign}Inf is not a whole number")?;
                } else {
                    write!(f, "{value} is not a whole number")?;
                }
                match element {
                    Some(position) => write!(f, " (element {position})"),
                    None => Ok(()),
                }
            }
            RSerdeError::InvalidUtf8 => {
                write!(f, "invalid UTF-8 in R string")
            }
            RSerdeError::NonStringKey => {
                write!(f, "map keys must be strings for R named lists")
            }
            RSerdeError::UnsupportedType { sexptype } => {
                write!(f, "unsupported R type: SEXPTYPE {}", sexptype)
            }
        }
    }
}

impl std::error::Error for RSerdeError {}

impl RConditionData for RSerdeError {
    fn message(&self) -> String {
        self.to_string()
    }

    fn class(&self) -> Vec<String> {
        vec![SERDE_ERROR_CLASS.to_owned()]
    }
}
