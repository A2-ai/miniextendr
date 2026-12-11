//! Examples demonstrating R custom connections from Rust.
//!
//! This module shows how to use the connections API to create R connections
//! backed by Rust types. Requires the `connections` feature.

#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
use miniextendr_api::connection::{RConnectionImpl, RConnectionIo, RCustomConnection};
#[cfg(feature = "connections")]
use miniextendr_api::miniextendr;
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
use miniextendr_api::prelude::SEXP;
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
use std::io::Cursor;

// region: Example 1: In-memory buffer connection (Read + Write + Seek)

/// In-memory buffer that can be used as an R connection.
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
struct MemoryBuffer {
    data: Vec<u8>,
    position: usize,
}

#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
impl MemoryBuffer {
    fn new() -> Self {
        Self {
            data: Vec::new(),
            position: 0,
        }
    }

    fn with_data(data: Vec<u8>) -> Self {
        Self { data, position: 0 }
    }
}

#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
impl RConnectionImpl for MemoryBuffer {
    fn open(&mut self) -> bool {
        self.position = 0;
        true
    }

    fn read(&mut self, buf: &mut [u8]) -> usize {
        let available = self.data.len().saturating_sub(self.position);
        let to_read = buf.len().min(available);
        if to_read > 0 {
            buf[..to_read].copy_from_slice(&self.data[self.position..self.position + to_read]);
            self.position += to_read;
        }
        to_read
    }

    fn write(&mut self, buf: &[u8]) -> usize {
        // Extend buffer if necessary
        let end_pos = self.position + buf.len();
        if end_pos > self.data.len() {
            self.data.resize(end_pos, 0);
        }
        self.data[self.position..end_pos].copy_from_slice(buf);
        self.position = end_pos;
        buf.len()
    }

    fn seek(&mut self, where_: f64, origin: i32, _rw: i32) -> f64 {
        // Handle position query
        if where_.is_nan() {
            return self.position as f64;
        }

        let new_pos = match origin {
            1 => where_.max(0.0) as usize, // Start
            2 => {
                // Current
                let offset = where_ as isize;
                if offset < 0 && (-offset as usize) > self.position {
                    0
                } else {
                    (self.position as isize + offset) as usize
                }
            }
            3 => {
                // End
                let offset = where_ as isize;
                if offset < 0 && (-offset as usize) > self.data.len() {
                    0
                } else {
                    (self.data.len() as isize + offset) as usize
                }
            }
            _ => panic!("unknown seek origin {origin}"),
        };

        // R returns the previous position, unlike std::io::Seek.
        let previous = miniextendr_api::coerce::TryCoerce::<f64>::try_coerce(self.position)
            .expect("connection position is representable in R");
        self.position = new_pos.min(self.data.len());
        previous
    }

    fn flush(&mut self) -> i32 {
        0 // Success (nothing to flush for in-memory buffer)
    }
}

/// Create an empty in-memory connection for reading and writing.
///
/// @return A custom R connection backed by an in-memory buffer
/// @examples
/// \dontrun{
/// conn <- memory_connection()
/// writeLines("Hello, World!", conn)
/// seek(conn, 0)
/// readLines(conn)  # "Hello, World!"
/// close(conn)
/// }
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
#[miniextendr(noexport)]
pub fn memory_connection() -> SEXP {
    RCustomConnection::new()
        .description("memory buffer")
        .mode("r+b")
        .class_name("memoryConnection")
        .can_read(true)
        .can_write(true)
        .can_seek(true)
        .text(false)
        .build(MemoryBuffer::new())
}

/// Create a memory connection pre-filled with the given string.
///
/// @param content Initial content for the buffer
/// @return A custom R connection for reading the content
/// @examples
/// \dontrun{
/// conn <- string_input_connection("line1\nline2\nline3")
/// readLines(conn)  # c("line1", "line2", "line3")
/// close(conn)
/// }
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
#[miniextendr(noexport)]
pub fn string_input_connection(content: &str) -> SEXP {
    RCustomConnection::new()
        .description("string input")
        .mode("r")
        .class_name("stringInputConnection")
        .can_read(true)
        .can_write(false)
        .can_seek(true)
        .text(true)
        .build(MemoryBuffer::with_data(content.as_bytes().to_vec()))
}
// endregion

// region: Example 2: Counter connection (generates numeric data on-the-fly)

/// A connection that generates sequential integers as text lines.
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
struct CounterConnection {
    current: i32,
    max: i32,
    buffer: Vec<u8>,
    buffer_pos: usize,
}

#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
impl CounterConnection {
    fn new(start: i32, end: i32) -> Self {
        Self {
            current: start,
            max: end,
            buffer: Vec::new(),
            buffer_pos: 0,
        }
    }

    fn fill_buffer(&mut self) {
        if self.current <= self.max && self.buffer_pos >= self.buffer.len() {
            // Generate next line
            self.buffer = format!("{}\n", self.current).into_bytes();
            self.buffer_pos = 0;
            self.current += 1;
        }
    }
}

#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
impl RConnectionImpl for CounterConnection {
    fn read(&mut self, buf: &mut [u8]) -> usize {
        self.fill_buffer();

        let available = self.buffer.len().saturating_sub(self.buffer_pos);
        if available == 0 {
            return 0; // EOF
        }

        let to_read = buf.len().min(available);
        buf[..to_read].copy_from_slice(&self.buffer[self.buffer_pos..self.buffer_pos + to_read]);
        self.buffer_pos += to_read;
        to_read
    }
}

/// Create a connection that generates sequential integers.
///
/// @param start First integer to generate
/// @param end Last integer to generate (inclusive)
/// @return A read-only connection that generates one integer per line
/// @examples
/// \dontrun{
/// conn <- counter_connection(1L, 5L)
/// readLines(conn)  # c("1", "2", "3", "4", "5")
/// close(conn)
/// }
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
#[miniextendr(noexport)]
pub fn counter_connection(start: i32, end: i32) -> SEXP {
    RCustomConnection::new()
        .description(format!("counter {}:{}", start, end).as_str())
        .mode("r")
        .class_name("counterConnection")
        .can_read(true)
        .can_write(false)
        .can_seek(false)
        .text(true)
        .build(CounterConnection::new(start, end))
}
// endregion

// region: Example 3: std::io adapter (using Cursor for in-memory Read+Write+Seek)

/// Create a connection using Rust's std::io Cursor.
///
/// Demonstrates the RConnectionIo adapter for wrapping std::io types.
///
/// @param data Initial data for the cursor
/// @return A read-write-seekable connection backed by a Cursor
/// @examples
/// \dontrun{
/// conn <- cursor_connection(charToRaw("Hello"))
/// rawToChar(readBin(conn, "raw", 5))  # "Hello"
/// seek(conn, 0)
/// writeBin(charToRaw("Hi!!!"), conn)
/// seek(conn, 0)
/// rawToChar(readBin(conn, "raw", 5))  # "Hi!!!"
/// close(conn)
/// }
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
#[miniextendr(noexport)]
pub fn cursor_connection(data: Vec<u8>) -> SEXP {
    let cursor = Cursor::new(data);
    RConnectionIo::new(cursor)
        .description("Rust Cursor")
        .mode("r+b")
        .class_name("cursorConnection")
        .build_read_write_seek()
}

/// Create an empty cursor connection for writing.
///
/// @return A write-seekable connection starting empty
/// @examples
/// \dontrun{
/// conn <- empty_cursor_connection()
/// writeBin(as.raw(1:10), conn)
/// seek(conn, 0)
/// readBin(conn, "raw", 10)  # raw(10): 01 02 03 04 05 06 07 08 09 0a
/// close(conn)
/// }
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
#[miniextendr(noexport)]
pub fn empty_cursor_connection() -> SEXP {
    let cursor: Cursor<Vec<u8>> = Cursor::new(Vec::new());
    RConnectionIo::new(cursor)
        .description("empty cursor")
        .mode("w+b")
        .class_name("cursorConnection")
        .build_read_write_seek()
}
// endregion

// region: Example 4: Transform connection (applies a transformation on read)

/// A connection that transforms input data.
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
struct TransformConnection<F>
where
    F: Fn(u8) -> u8 + 'static,
{
    data: Vec<u8>,
    position: usize,
    transform: F,
}

#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
impl<F: Fn(u8) -> u8 + 'static> TransformConnection<F> {
    fn new(data: Vec<u8>, transform: F) -> Self {
        Self {
            data,
            position: 0,
            transform,
        }
    }
}

#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
impl<F: Fn(u8) -> u8 + 'static> RConnectionImpl for TransformConnection<F> {
    fn read(&mut self, buf: &mut [u8]) -> usize {
        let available = self.data.len().saturating_sub(self.position);
        let to_read = buf.len().min(available);

        for (i, slot) in buf.iter_mut().enumerate().take(to_read) {
            *slot = (self.transform)(self.data[self.position + i]);
        }
        self.position += to_read;
        to_read
    }
}

/// Create a connection that returns uppercase text.
///
/// @param text Input text to transform
/// @return A read-only connection that returns uppercase text
/// @examples
/// \dontrun{
/// conn <- uppercase_connection("hello world")
/// readLines(conn)  # "HELLO WORLD"
/// close(conn)
/// }
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
#[miniextendr(noexport)]
pub fn uppercase_connection(text: &str) -> SEXP {
    let data = text.as_bytes().to_vec();
    let transform = |b: u8| {
        if b.is_ascii_lowercase() {
            b.to_ascii_uppercase()
        } else {
            b
        }
    };
    RCustomConnection::new()
        .description("uppercase transform")
        .mode("r")
        .class_name("uppercaseConnection")
        .can_read(true)
        .can_write(false)
        .can_seek(false)
        .text(true)
        .build(TransformConnection::new(data, transform))
}

/// Create a connection that ROT13-encodes text.
///
/// @param text Input text to encode
/// @return A read-only connection that returns ROT13-encoded text
/// @examples
/// \dontrun{
/// conn <- rot13_connection("hello")
/// readLines(conn)  # "uryyb"
/// close(conn)
/// # Applying ROT13 twice returns the original
/// conn2 <- rot13_connection("uryyb")
/// readLines(conn2)  # "hello"
/// }
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
#[miniextendr(noexport)]
pub fn rot13_connection(text: &str) -> SEXP {
    let data = text.as_bytes().to_vec();
    let transform = |b: u8| {
        if b.is_ascii_lowercase() {
            b'a' + (b - b'a' + 13) % 26
        } else if b.is_ascii_uppercase() {
            b'A' + (b - b'A' + 13) % 26
        } else {
            b
        }
    };
    RCustomConnection::new()
        .description("ROT13 transform")
        .mode("r")
        .class_name("rot13Connection")
        .can_read(true)
        .can_write(false)
        .can_seek(false)
        .text(true)
        .build(TransformConnection::new(data, transform))
}
// endregion

// region: Example 5: A stream whose I/O fails (#1923)

/// A stream that refuses every read, write, flush and seek.
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
struct RefusingStream {
    flush_os_error: Option<i32>,
}

#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
fn refused(operation: &str) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!("{operation} refused"),
    )
}

#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
impl std::io::Read for RefusingStream {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Err(refused("read"))
    }
}

#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
impl std::io::Write for RefusingStream {
    fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
        Err(refused("write"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(match self.flush_os_error {
            Some(code) => std::io::Error::from_raw_os_error(code),
            None => refused("flush"),
        })
    }
}

#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
impl std::io::Seek for RefusingStream {
    fn seek(&mut self, _pos: std::io::SeekFrom) -> std::io::Result<u64> {
        Err(refused("seek"))
    }
}

/// Create a connection whose every read, write, flush and seek fails.
///
/// Each failure raises an R error of class `miniextendr_connection_io_error`
/// with the fields `operation`, `io_kind` and `os_error`. Closing it flushes
/// the stream, which fails too: `close()` warns "Problem closing connection"
/// and returns `-1L`.
///
/// @param flush_os_error Optional OS error number for a failed flush.
/// @return A read-write-seekable connection backed by a failing stream
/// @examples
/// \dontrun{
/// conn <- failing_io_connection()
/// tryCatch(
///   readBin(conn, "raw", 1L),
///   miniextendr_connection_io_error = function(e) e$operation
/// )  # "read"
/// suppressWarnings(close(conn))  # -1L
/// }
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
#[miniextendr(noexport)]
pub fn failing_io_connection(#[miniextendr(default = "NULL")] flush_os_error: Option<i32>) -> SEXP {
    RConnectionIo::new(RefusingStream { flush_os_error })
        .description("failing stream")
        .build_read_write_seek()
}
// endregion

// region: Standard stream and null connection fixtures — issues #175 + #176

/// Return R's stdout() terminal connection from Rust.
///
/// Used in tests to verify the type round-trips correctly.
/// @return R's stdout connection object.
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_get_stdout() -> miniextendr_api::connection::RStdout {
    miniextendr_api::connection::RStdout
}

/// Return R's stderr() terminal connection from Rust.
///
/// Used in tests to verify the type round-trips correctly.
/// @return R's stderr connection object.
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_get_stderr() -> miniextendr_api::connection::RStderr {
    miniextendr_api::connection::RStderr
}

/// Write a message to R's stderr connection from Rust.
///
/// Useful for capturing stderr output from Rust code via `capture.output()`.
/// @param message Character string to emit on stderr.
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_write_to_stderr(message: String) {
    use miniextendr_api::connection::RStderr;
    use std::io::Write;
    let mut e = RStderr;
    writeln!(e, "{message}").expect("write to RStderr failed");
}

/// Read R's console input with `std::io::Read` on `RStdin`, until the end of
/// the input.
///
/// Each read fills a `size`-byte buffer and becomes one element of the
/// result, so the result shows where the reads stopped. The tests feed the
/// input to a child R's console (issue #1912).
/// @param size Buffer size in bytes.
/// @return Character vector with one element per read.
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_stdin_read_chunks(size: usize) -> Vec<String> {
    use miniextendr_api::connection::RStdin;
    use std::io::Read;
    let mut buf = vec![0u8; size];
    let mut chunks = Vec::new();
    loop {
        let n = RStdin.read(&mut buf).expect("read from RStdin failed");
        if n == 0 {
            break;
        }
        chunks.push(String::from_utf8_lossy(&buf[..n]).into_owned());
    }
    chunks
}

/// Read up to `n` lines of R's console input with `RStdin::lines()`.
///
/// @param n Maximum number of lines.
/// @return Character vector of the lines, without their line terminators.
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_stdin_lines(n: usize) -> Vec<String> {
    use miniextendr_api::connection::RStdin;
    RStdin
        .lines()
        .take(n)
        .collect::<std::io::Result<_>>()
        .expect("read from RStdin failed")
}

/// Read `size` bytes of R's console input with `std::io::Read`, then the
/// rest of that line and the next line with `BufRead::read_line`.
///
/// Each step goes through a new `RStdin` handle, so the result shows that
/// they all read one stream.
/// @param size Buffer size in bytes for the first read.
/// @return Character vector: the first read, the rest of its line (through
///   `RStdin::lock()`), the next line (through `RStdin::read_line()`).
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_stdin_read_then_lines(size: usize) -> Vec<String> {
    use miniextendr_api::connection::RStdin;
    use std::io::{BufRead, Read};
    let mut buf = vec![0u8; size];
    let n = RStdin.read(&mut buf).expect("read from RStdin failed");
    let first = String::from_utf8_lossy(&buf[..n]).into_owned();
    let mut rest = String::new();
    RStdin
        .lock()
        .read_line(&mut rest)
        .expect("read_line through RStdinLock failed");
    let mut next = String::new();
    RStdin
        .read_line(&mut next)
        .expect("RStdin::read_line failed");
    vec![first, rest, next]
}

/// Open a null device connection from Rust and return it to R.
///
/// The no-arg signature makes this eligible for the gctorture GC sweep.
/// The returned connection is open; R will close it when it is GC'd or
/// when the caller calls `close()` on it.
/// @return An open write-only connection to the null device.
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_get_null_connection() -> miniextendr_api::connection::RNullConnection {
    miniextendr_api::connection::RNullConnection::new()
}

/// Write a message to a new null connection from Rust (output discarded).
///
/// Exercises the full write path: allocate → write → auto-close on drop.
/// @param message Character string to write (discarded by null device).
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_write_to_null(message: String) {
    use miniextendr_api::connection::RNullConnection;
    use std::io::Write;
    let mut n = RNullConnection::new();
    writeln!(n, "{message}").expect("write to RNullConnection failed");
}

/// Write a line to a connection the R caller passes in.
///
/// The `RNullConnection` handle borrows `con`: dropping it at the end of the
/// call leaves the connection open, so the caller can keep writing to it.
/// @param con An open, write-capable connection, such as `file(path, "w")`.
/// @param text Line to write.
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_null_conn_write(con: miniextendr_api::connection::RNullConnection, text: String) {
    use std::io::Write;
    let mut con = con;
    writeln!(con, "{text}").expect("write to borrowed connection failed");
}

/// Close a borrowed `RNullConnection` handle, then write through it.
///
/// `close()` on a borrowed handle stops the handle and leaves the caller's
/// connection open.
/// @param con An open, write-capable connection, such as `file(path, "w")`.
/// @return `TRUE` when the handle refused the write after `close()`.
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_null_conn_close_then_write(con: miniextendr_api::connection::RNullConnection) -> bool {
    use std::io::Write;
    let mut con = con;
    con.close();
    con.write_all(b"after close\n").is_err()
}

/// Open a null connection, then panic while it is still open.
///
/// The panic's unwind drops the handle, which closes its connection; the
/// panic itself reaches R as an error.
/// @param message Panic message.
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_null_conn_panic_while_open(message: String) {
    let _null = miniextendr_api::connection::RNullConnection::new();
    panic!("{message}");
}

// endregion

// region: txtProgressBar fixtures — issue #177

/// Run a style-3 progress bar from 0 to n on stdout.
///
/// Drives the full set/drop lifecycle; auto-closes when the function returns.
/// @param n Integer upper bound (the bar goes from 0 to n inclusive).
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_run_progress(n: i32) -> Result<(), String> {
    use miniextendr_api::txt_progress_bar::RTxtProgressBar;
    let pb = RTxtProgressBar::builder(0.0, f64::from(n)).style(3).build();
    for i in 0..=n {
        pb.set(f64::from(i))?;
    }
    Ok(())
}

/// Run a style-3 progress bar from 0 to n, routing output to R's stderr.
///
/// Lets tests verify the `file` builder option works and that output appears
/// on the message channel (where `sink(type="message")` can capture it).
/// @param n Integer upper bound.
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_run_progress_to_stderr(n: i32) -> Result<(), String> {
    use miniextendr_api::connection::RStderr;
    use miniextendr_api::into_r::IntoR;
    use miniextendr_api::txt_progress_bar::RTxtProgressBar;
    let pb = RTxtProgressBar::builder(0.0, f64::from(n))
        .style(3)
        .file(RStderr.into_sexp())
        .build();
    for i in 0..=n {
        pb.set(f64::from(i))?;
    }
    Ok(())
}

/// No-arg GC-stress fixture for RTxtProgressBar (see #430).
///
/// Creates a bar, advances it once, then lets it close on drop.
/// Called from the gctorture sweep to exercise precious-list GC discipline.
#[cfg(feature = "connections")]
#[miniextendr(noexport)]
pub fn gc_stress_txt_progress_bar() -> Result<(), String> {
    use miniextendr_api::txt_progress_bar::RTxtProgressBar;
    let pb = RTxtProgressBar::builder(0.0, 1.0).style(1).build();
    pb.set(1.0)
}

/// Exercise the explicit `close()` path — Drop is a no-op after this.
///
/// Returns `TRUE` if `close()` succeeded. After `close()` consumes `self`,
/// the `Drop` impl is skipped via `mem::forget`, so no double-close occurs.
/// @param n Integer upper bound (bar goes from 0 to n inclusive).
/// @return Logical `TRUE` if explicit close succeeded without error.
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_run_progress_explicit_close(n: i32) -> Result<bool, String> {
    use miniextendr_api::txt_progress_bar::RTxtProgressBar;
    let pb = RTxtProgressBar::builder(0.0, f64::from(n)).style(3).build();
    for i in 0..=n {
        pb.set(f64::from(i))?;
    }
    Ok(pb.close().is_ok())
}

/// Set a progress bar the R caller passes in, and read the value back.
///
/// The `RTxtProgressBar` handle borrows `pb`: dropping it at the end of the
/// call leaves the bar open, so the caller can keep updating it.
/// @param pb A `utils::txtProgressBar()` object.
/// @param value Value to set.
/// @return The bar's value after the update.
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_txt_progress_bar_set(
    pb: miniextendr_api::txt_progress_bar::RTxtProgressBar,
    value: f64,
) -> f64 {
    pb.set(value).expect("setTxtProgressBar() failed");
    pb.get().expect("getTxtProgressBar() failed")
}

/// Explicitly close a borrowed `RTxtProgressBar` handle.
///
/// `close()` on a borrowed handle gives up the handle and leaves the caller's
/// bar open.
/// @param pb A `utils::txtProgressBar()` object.
/// @return `TRUE` when `close()` succeeded.
#[cfg(feature = "connections")]
#[miniextendr]
pub fn rust_txt_progress_bar_close(pb: miniextendr_api::txt_progress_bar::RTxtProgressBar) -> bool {
    pb.close().is_ok()
}

// endregion

// region: Close flushes a buffered writer (#2043)

/// Buffered writers flush explicitly during close, before their Drop runs.
/// @noRd
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
#[miniextendr(noexport)]
pub fn buffered_connection_close_bytes() -> Vec<u8> {
    use miniextendr_api::OwnedProtect;
    use miniextendr_api::expression::RCall;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    struct Sink {
        bytes: Rc<RefCell<Vec<u8>>>,
        flushes: Rc<Cell<usize>>,
    }
    impl std::io::Write for Sink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.bytes.borrow_mut().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.flushes.set(self.flushes.get() + 1);
            Ok(())
        }
    }
    let bytes = Rc::new(RefCell::new(Vec::new()));
    let flushes = Rc::new(Cell::new(0));
    let writer = std::io::BufWriter::with_capacity(
        32,
        Sink {
            bytes: bytes.clone(),
            flushes: flushes.clone(),
        },
    );
    unsafe {
        let conn = OwnedProtect::new(RConnectionIo::new(writer).build_write());
        RCall::new("writeBin")
            .arg_value(b"buffered".as_slice())
            .arg(conn.get())
            .eval_base()
            .unwrap();
        assert!(bytes.borrow().is_empty());
        RCall::new("close").arg(conn.get()).eval_base().unwrap();
    }
    // BufWriter's Drop writes buffered bytes, but never calls the underlying
    // writer's flush. This proves the explicit close path did so.
    assert_eq!(flushes.get(), 1);
    Rc::try_unwrap(bytes)
        .expect("closed connection released its sink")
        .into_inner()
}

// endregion
