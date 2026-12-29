//! Fixtures for `s3(r_data_accessors, lookup = "list", list_methods)`
//! (#2896): `length`, `[`, `c`, `unlist` and `with` on `as.list(x)`.
//!
//! - `ListRecord` (`list_record`): fields of several kinds, a private field,
//!   a field fallback, and a `child` that can hold another pointer.
//! - `ListPoint` (`list_point`): a second class with the methods, which
//!   refuses every read of a restored pointer.
//!
//! A class without the option is `SidecarS3Get` in `rdata_sidecar_tests.rs`.
//! Tests live in `rpkg/tests/testthat/test-sidecar-list-methods.R`.

use miniextendr_api::externalptr::{Computed, ExternalPtr, RSidecar, Sidecar};
use miniextendr_api::miniextendr;
use miniextendr_api::prelude::SEXP;

// region: list_record

/// A record that answers like a list of `level`, `double`, `label`, `child`.
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(s3)]
pub struct ListRecord {
    #[r_data]
    _r: RSidecar,

    /// The level, a struct field.
    #[r_data]
    pub level: i32,

    /// `level * 2`, computed.
    #[r_data(get = "Self::doubled")]
    pub double: Computed,

    /// A label, `NULL` for none.
    #[r_data(null_if_none)]
    pub label: Option<String>,

    /// Any R value, kept in the pointer's protection list.
    #[r_data]
    pub child: Sidecar<SEXP>,

    /// No R field, so no method sees it.
    secret: i32,
    reads: std::cell::Cell<i32>,
}

impl ListRecord {
    /// `level * 2`.
    fn doubled(&self) -> i32 {
        self.reads.set(self.reads.get() + 1);
        self.level * 2
    }

    /// `extra`, else `None`: `x$extra` reads it, `as.list(x)` doesn't.
    fn setting(&self, name: &str) -> Option<i32> {
        (name == "extra").then_some(self.secret)
    }
}

/// The readers, the writers and the list methods of `list_record`.
#[miniextendr(
    s3(
        r_data_accessors,
        lookup = "list",
        list_methods(selective),
        fallback = "Self::setting"
    ),
    class = "list_record"
)]
impl ListRecord {
    /// Create a `list_record`.
    /// @param level The level.
    /// @param child Any R value, another `list_record` included.
    pub fn new(level: i32, #[miniextendr(default = "NULL")] child: SEXP) -> Self {
        ListRecord {
            _r: RSidecar,
            level,
            double: Computed,
            label: None,
            child: Sidecar::new(child),
            secret: 99,
            reads: std::cell::Cell::new(0),
        }
    }
}

/// Number of evaluations of the computed field.
/// @param x A `list_record`.
#[miniextendr(noexport)]
pub fn list_record_reads(x: &ListRecord) -> i32 {
    x.reads.get()
}

/// Reads a `list_record` argument by reference.
/// @param x A `list_record`.
#[miniextendr(noexport)]
pub fn list_record_level(x: &ListRecord) -> i32 {
    x.level
}

/// Takes a `list_record` handle and hands it back.
/// @param x A `list_record`.
#[miniextendr(noexport)]
pub fn list_record_identity(x: ExternalPtr<ListRecord>) -> ExternalPtr<ListRecord> {
    x
}
// endregion

// region: list_point

/// A point that answers like a list of `px`.
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(s3, restored(class = "list_point_saved", refuse = "every_read"))]
pub struct ListPoint {
    #[r_data]
    _r: RSidecar,

    /// The coordinate.
    #[r_data]
    pub px: f64,
}

/// The readers and the list methods of `list_point`.
#[miniextendr(
    s3(r_data_accessors = "get", lookup = "list", list_methods),
    class = "list_point"
)]
impl ListPoint {
    /// Create a `list_point`.
    /// @param px The coordinate.
    pub fn new(px: f64) -> Self {
        ListPoint { _r: RSidecar, px }
    }
}
// endregion
