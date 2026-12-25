//! State of an R connection read from Rust (`ConnectionCapabilities`), and a
//! connection fed by a Rust byte iterator (`IteratorReader`).

use miniextendr_api::connection::{
    ConnectionCapabilities, connection_description, connection_mode, is_binary_mode,
};
use miniextendr_api::{NamedListBuilder, SEXP, miniextendr};

/// What Rust reads about a connection.
/// @param con An R connection.
#[miniextendr]
pub fn connection_state(con: SEXP) -> NamedListBuilder {
    // SAFETY: R's main thread; the caller passes a connection.
    let (caps, mode, description, binary) = unsafe {
        (
            ConnectionCapabilities::from_sexp(con),
            connection_mode(con),
            connection_description(con),
            is_binary_mode(con),
        )
    };
    let mut out = NamedListBuilder::new();
    out.push("can_read", caps.can_read);
    out.push("can_write", caps.can_write);
    out.push("can_seek", caps.can_seek);
    out.push("text", caps.is_text);
    out.push("open", caps.is_open);
    out.push("blocking", caps.is_blocking);
    out.push("mode", mode);
    out.push("description", description);
    out.push("binary", binary);
    out
}

/// Whether the raw handle of a connection reports the same state as the
/// connection object: `can_read`, `can_write`, `can_seek`, `text`, `open`,
/// `blocking`.
/// @param con An R connection.
#[cfg(r_4_6)]
#[miniextendr(noexport)]
pub fn connection_handle_agrees(con: SEXP) -> bool {
    use miniextendr_api::connection::get_connection;
    // SAFETY: R's main thread; the caller passes a connection.
    let (object, handle) = unsafe {
        (
            ConnectionCapabilities::from_sexp(con),
            ConnectionCapabilities::from_handle(get_connection(con)),
        )
    };
    format!("{object:?}") == format!("{handle:?}")
}

/// A read-only connection over the lines `1` to `n`, produced one byte at a
/// time by a Rust iterator.
/// @param n Last line.
#[cfg(any(r_4_6, feature = "nonapi"))]
#[miniextendr(noexport)]
pub fn iterator_connection(n: i32) -> SEXP {
    use miniextendr_api::connection::{IteratorReader, RConnectionIo};
    let bytes = (1..=n).flat_map(|i| format!("{i}\n").into_bytes());
    RConnectionIo::new(IteratorReader::new(bytes))
        .description("Rust iterator")
        .mode("r")
        .build_read()
}
