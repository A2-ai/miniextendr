//! Error types for fallible [`IntoR`](crate::into_r::IntoR) conversions.
//!
//! [`IntoRError`] is returned by `try_into_sexp` when conversion fails
//! (e.g., string exceeds R's `i32` length limit, or fields of a tuple fail).

use crate::RValue;
use crate::condition::{ConditionData, ConditionKind, RCondition, RConditionData};
use crate::from_r::BatchedErrors;

/// Error returned by [`IntoR::try_into_sexp`](crate::into_r::IntoR::try_into_sexp)
/// for types whose conversion to R can fail.
///
/// # Variants
///
/// - `StringTooLong`: a Rust string exceeds R's `i32` length limit (~2 GB)
/// - `LengthOverflow`: a collection length exceeds R's `R_xlen_t` capacity
/// - `DimensionOverflow`: an array axis exceeds the integer limit of R’s `dim` attribute
/// - `Elements`: elements of a container failed to convert (a tuple's
///   fields, map values or rows of a list), each with its own condition
///
/// It implements [`RConditionData`]. Returned from a `#[miniextendr]`
/// function, an `Elements` error raises the batched message, the class every
/// failing element shares (else none beyond `rust_error`) and `e$errors`,
/// one entry per failing element: see [`FailedElements`].
#[derive(Debug, Clone)]
pub enum IntoRError {
    /// A string's byte length exceeds `i32::MAX`.
    StringTooLong {
        /// Actual byte length of the string.
        len: usize,
    },
    /// A collection's element count exceeds the target R vector capacity.
    LengthOverflow {
        /// Actual element count.
        len: usize,
    },
    /// An axis is too large for R’s integer dimensions.
    DimensionOverflow {
        /// Number of elements along the axis.
        len: usize,
    },
    /// Elements of a container failed to convert.
    Elements(FailedElements),
}

/// Check the R vector limit, which is below isize::MAX on 64-bit R.
pub(crate) fn r_length(len: usize) -> Result<crate::R_xlen_t, IntoRError> {
    if len as u64 > crate::sexp_types::R_XLEN_T_MAX {
        return Err(IntoRError::LengthOverflow { len });
    }
    crate::R_xlen_t::try_from(len).map_err(|_| IntoRError::LengthOverflow { len })
}

/// Check a string's byte length against R's limit for one string.
pub(crate) fn r_string_length(len: usize) -> Result<i32, IntoRError> {
    i32::try_from(len).map_err(|_| IntoRError::StringTooLong { len })
}

/// Convert one Rust axis length to the integer stored in an R `dim` attribute.
#[cfg(any(feature = "ndarray", feature = "nalgebra", feature = "rayon"))]
pub(crate) fn r_dimension(len: usize) -> Result<i32, IntoRError> {
    i32::try_from(len).map_err(|_| IntoRError::DimensionOverflow { len })
}

impl IntoRError {
    /// Leave a conversion that has no `Result` to return with this error as
    /// the R condition a failed `try_into_sexp` gives.
    #[cold]
    pub(crate) fn raise(self) -> ! {
        RCondition::from_data(&self).raise()
    }
}

impl std::fmt::Display for IntoRError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IntoRError::StringTooLong { len } => {
                write!(
                    f,
                    "string byte length {} exceeds R's i32 limit ({})",
                    len,
                    i32::MAX
                )
            }
            IntoRError::DimensionOverflow { len } => {
                write!(
                    f,
                    "array dimension {len} exceeds R's i32 limit ({})",
                    i32::MAX
                )
            }
            IntoRError::LengthOverflow { len } => {
                write!(f, "collection length {} overflows R vector capacity", len)
            }
            IntoRError::Elements(failed) => f.write_str(&failed.message),
        }
    }
}

impl std::error::Error for IntoRError {}

/// The condition an `IntoRError` raises in R: its message; for `Elements`
/// the shared class of the failing elements and their conditions as
/// `e$errors`.
impl RConditionData for IntoRError {
    fn message(&self) -> String {
        self.to_string()
    }

    fn class(&self) -> Vec<String> {
        match self {
            IntoRError::Elements(failed) => failed.class.clone(),
            IntoRError::StringTooLong { .. }
            | IntoRError::LengthOverflow { .. }
            | IntoRError::DimensionOverflow { .. } => Vec::new(),
        }
    }

    fn data(&self) -> Option<ConditionData> {
        match self {
            IntoRError::Elements(failed) => {
                let entries = failed.elements.iter().map(|element| {
                    error_entry(
                        &element.index,
                        element.key.as_deref(),
                        element.condition.clone(),
                    )
                });
                Some(vec![(
                    crate::condition::ERRORS_FIELD.to_owned(),
                    RValue::List(entries.collect()),
                )])
            }
            IntoRError::StringTooLong { .. }
            | IntoRError::LengthOverflow { .. }
            | IntoRError::DimensionOverflow { .. } => None,
        }
    }

    /// The `.mx_errors` field of `Elements` is the framework's own.
    fn __mx_keeps_internal_fields(&self) -> bool {
        true
    }
}

/// The elements of a container whose conversion to R failed (a tuple's
/// fields, the rows of a `Vec` of tuples, the elements of an `AsJsonVec`):
/// the batched message, the class
/// they share and each failing element's own condition with its position.
///
/// Raised in R (`kind = "result_err"`):
///
/// - the message names every failing position, in the grammar of every
///   batched conversion: `map keys must be strings for R named lists
///   (element 2)`;
/// - the class vector is the one every failing element has, when they all
///   have the same, so a handler for the element's class catches the
///   container as it catches the element alone; when they differ (or have
///   none) the error has only the `rust_error` classes;
/// - `e$errors` is a list with one entry per failing element,
///   `list(index = , condition = )`: `index` is its position, numbered as R
///   counts (`2L` for a tuple's second field, `c(3L, 2L)` for the second
///   field of a `Vec` of tuples' third row), and `condition` the condition
///   the element raises as a return value of its own, with its classes,
///   message and fields. A failed map value also carries its entry name in `key`.
///
/// `e$errors` lists every failure. Only the message stops at the first ten,
/// ending `; and N more`. The shared class is decided over every failure.
#[derive(Debug, Clone)]
pub struct FailedElements {
    message: String,
    class: Vec<String>,
    elements: Vec<FailedElement>,
}

impl FailedElements {
    /// The batched message, naming every failing position.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The classes every failing element shares; empty when they differ.
    pub fn class(&self) -> &[String] {
        &self.class
    }

    /// The listed failing elements, in the order they failed.
    pub fn elements(&self) -> &[FailedElement] {
        &self.elements
    }
}

/// One failing element of a [`FailedElements`]: its position and the parts
/// of its condition.
#[derive(Debug, Clone)]
pub struct FailedElement {
    /// Position path, numbered as R counts (1-based).
    index: Vec<usize>,
    key: Option<String>,
    condition: RCondition,
}

impl FailedElement {
    /// Capture one cause before its original conversion error is dropped.
    #[track_caller]
    pub(crate) fn new<E: RConditionData + ?Sized>(
        index: usize,
        key: Option<String>,
        error: &E,
    ) -> Self {
        let parts = crate::condition::into_r_err_parts(error);
        Self {
            index: vec![index + 1],
            key,
            condition: RCondition {
                kind: ConditionKind::ResultErr,
                message: parts.message,
                class: parts.class,
                data: parts.data,
                call: parts.call,
                r_condition: parts.r_condition,
                parent: parts.parent,
            },
        }
    }

    /// The element's position, numbered as R counts: one number for a field
    /// or an element, the row then the field for a `Vec` of tuples.
    pub fn index(&self) -> &[usize] {
        &self.index
    }

    /// The map entry's key, if this element came from a named map.
    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    /// The element's own message.
    pub fn message(&self) -> &str {
        &self.condition.message
    }

    /// The element's own classes.
    pub fn class(&self) -> &[String] {
        &self.condition.class
    }

    /// The element's own fields.
    pub fn data(&self) -> Option<&ConditionData> {
        self.condition.data.as_ref()
    }
}

/// One entry in `e$errors`, shared by failed conversions and sibling causes.
pub(crate) fn error_entry(
    index: &[usize],
    key: Option<&str>,
    condition: RCondition,
) -> (Option<String>, RValue) {
    let mut entry = vec![
        (Some("index".into()), index_rvalue(index)),
        (
            Some("condition".into()),
            RValue::TaggedCondition(Box::new(condition)),
        ),
    ];
    if let Some(key) = key {
        entry.push((Some("key".into()), RValue::from(key)));
    }
    (None, RValue::List(entry))
}

/// A position path as R numbers it: an integer vector, or a double vector
/// for a position past R's integer range (a row of a long list).
pub(crate) fn index_rvalue(index: &[usize]) -> RValue {
    match index
        .iter()
        .map(|&position| i32::try_from(position).map(Some))
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(positions) => RValue::Integer(positions),
        // Positions of an R long vector stay below 2^52, so a double holds
        // them exactly.
        Err(_) => RValue::Double(index.iter().map(|&position| position as f64).collect()),
    }
}

/// The failures of a container's elements, folded into one
/// [`IntoRError::Elements`].
///
/// Each failure's message goes into a [`BatchedErrors`], so the message is
/// the one every batched conversion writes (it lists the first
/// [`BATCHED_ERROR_CAP`](crate::from_r::BATCHED_ERROR_CAP)). Every failure
/// keeps its condition parts for `e$errors` and takes part in the shared
/// class.
#[derive(Default)]
pub(crate) struct ElementFailures {
    batch: BatchedErrors,
    elements: Vec<FailedElement>,
    /// The class every failure so far has; `None` before the first, empty
    /// once two differ.
    class: Option<Vec<String>>,
}

impl ElementFailures {
    /// Record the failure of the element at 0-based `index`.
    #[track_caller]
    pub(crate) fn push<E: RConditionData + ?Sized>(&mut self, index: usize, error: &E) {
        self.push_entry(index, None, error);
    }

    /// Record a named or unnamed element. Map keys identify failures even
    /// when a hash map's iteration order changes.
    #[track_caller]
    pub(crate) fn push_entry<E: RConditionData + ?Sized>(
        &mut self,
        index: usize,
        key: Option<String>,
        error: &E,
    ) {
        self.push_failed(FailedElement::new(index, key, error));
    }

    /// Add a converted cause, including one cached by a lazy map.
    pub(crate) fn push_failed(&mut self, failed: FailedElement) {
        self.share(failed.condition.class.clone());
        self.batch
            .push(failed.index[0] - 1, || failed.condition.message.clone());
        self.elements.push(failed);
    }

    /// Record the failure of the row at 0-based `row`, itself a container
    /// (a tuple or map): its failed elements are listed with the row in front of
    /// their positions, its message is the row's reason.
    #[track_caller]
    pub(crate) fn push_row(&mut self, row: usize, error: IntoRError) {
        let IntoRError::Elements(failed) = error else {
            return self.push(row, &error);
        };
        self.share(failed.class);
        self.elements
            .extend(failed.elements.into_iter().map(|mut element| {
                element.index.insert(0, row + 1);
                element
            }));
        let message = failed.message;
        self.batch.push(row, || message);
    }

    /// Fold one failure's classes into the shared class.
    fn share(&mut self, class: Vec<String>) {
        match &mut self.class {
            None => self.class = Some(class),
            Some(shared) if *shared != class => shared.clear(),
            Some(_) => {}
        }
    }

    /// Whether any failure has been recorded.
    pub(crate) fn is_empty(&self) -> bool {
        self.batch.is_empty()
    }

    /// The one error for every failure recorded.
    pub(crate) fn into_error(self) -> IntoRError {
        IntoRError::Elements(FailedElements {
            message: self.batch.element_message(),
            class: self.class.unwrap_or_default(),
            elements: self.elements,
        })
    }
}

#[cfg(test)]
mod tests;
