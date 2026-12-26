//! High-level ALTREP data traits.
//!
//! These traits let you implement ALTREP behavior using `&self` methods instead of
//! raw `SEXP` callbacks. The library provides blanket implementations that handle
//! the SEXP extraction automatically.
//!
//! ## Quick Start
//!
//! For common types, just use them directly:
//!
//! ```ignore
//! // Vec<i32> already implements AltIntegerData
//! let altrep = create_altinteger(vec![1, 2, 3, 4, 5]);
//! ```
//!
//! For custom types, implement the relevant trait:
//!
//! ```ignore
//! struct Fibonacci { len: usize }
//!
//! impl AltrepLen for Fibonacci {
//!     fn altrep_len(&self) -> usize { self.len }
//! }
//!
//! impl AltIntegerData for Fibonacci {
//!     fn elt(&self, i: usize) -> i32 {
//!         // Compute fibonacci(i)
//!         unimplemented!()
//!     }
//! }
//! ```
//!
//! For simple field-based types, the `Altrep*` derive macros provide a shorter path:
//! they auto-implement `AltrepLen` and the matching `Alt*Data` trait, and can
//! optionally call the low-level `impl_alt*_from_data!` helpers.

#[macro_use]
mod summary;
mod buffer;
mod builtins;
mod core;
mod deque;
mod iter;
/// Helper macros for implementing ALTREP data traits.
pub mod macros;
mod optional;
pub(crate) use optional::OptionalIntegers;
mod rows;
#[doc(hidden)]
pub use rows::RowField;
mod slice;
pub(crate) use slice::SharedSlice;
mod stream;
mod traits;

pub use slice::{AltrepElement, AltrepFamily, AltrepSlice, family};
#[doc(hidden)]
pub use slice::{
    Elements, Indexed, Names, SliceValues, ValueOf, Walk, native_view, native_view_mut,
    set_map_altrep_names, set_slice_altrep_attributes,
};

pub use buffer::AltrepBuffer;
pub(crate) use core::cached_altrep_data2;
pub use core::{
    AltrepDataptr, AltrepExtract, AltrepExtractSubset, AltrepLen, AltrepRead, AltrepSerialize,
    InferBase, Logical, Sortedness, altrep_values_written, cached_numeric_dataptr,
    materialize_altrep_data2, materialized_altrep_data2, materialized_altrep_region,
    with_altrep_data1,
};
pub(crate) use core::{fill_region, with_data_borrow};
pub use iter::*;
pub use stream::*;
pub use traits::*;

#[cfg(test)]
mod tests;
