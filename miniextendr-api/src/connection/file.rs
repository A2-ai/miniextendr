//! File access for R connections.

use super::RConnectionIo;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// Open a file for an R connection, retaining the requested access flags.
///
/// A [`File`] implements both [`io::Read`] and [`io::Write`] even when the
/// operating system only allows one. These options configure [`OpenOptions`]
/// and the connection builder together. All flags start off.
///
/// To change the options over several R calls, keep the value in an
/// [`ExternalPtr<FileOpenOptions>`](struct@crate::ExternalPtr). Each open file
/// keeps the access it was given, even if the options later change.
///
/// ```no_run
/// use miniextendr_api::connection::FileOpenOptions;
///
/// let mut options = FileOpenOptions::new();
/// options.append(true).create(true);
/// assert!(options.can_write());
/// let builder = options.open("events.bin")?;
/// # Ok::<(), std::io::Error>(())
/// ```
#[derive(Clone, Debug, Default)]
pub struct FileOpenOptions {
    read: bool,
    write: bool,
    append: bool,
    truncate: bool,
    create: bool,
    create_new: bool,
}

crate::impl_typed_external!(FileOpenOptions);

impl FileOpenOptions {
    /// Start with all flags disabled, like [`OpenOptions::new`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Request read access.
    pub fn read(&mut self, enabled: bool) -> &mut Self {
        self.read = enabled;
        self
    }

    /// Request write access independently of append mode.
    pub fn write(&mut self, enabled: bool) -> &mut Self {
        self.write = enabled;
        self
    }

    /// Direct writes to the end of the file. This also grants write access.
    pub fn append(&mut self, enabled: bool) -> &mut Self {
        self.append = enabled;
        self
    }

    /// Truncate an existing file on open.
    pub fn truncate(&mut self, enabled: bool) -> &mut Self {
        self.truncate = enabled;
        self
    }

    /// Create the file if it is missing.
    pub fn create(&mut self, enabled: bool) -> &mut Self {
        self.create = enabled;
        self
    }

    /// Create a new file atomically, failing if it already exists.
    pub fn create_new(&mut self, enabled: bool) -> &mut Self {
        self.create_new = enabled;
        self
    }

    /// Whether a successfully opened file will permit reading.
    pub fn can_read(&self) -> bool {
        self.read
    }

    /// Whether a successfully opened file will permit writing.
    pub fn can_write(&self) -> bool {
        self.write || self.append
    }

    /// Whether writes will always append.
    pub fn is_append(&self) -> bool {
        self.append
    }

    /// Open the file and prepare a binary connection builder. Finish with
    /// [`RConnectionIo::build_read_write_seek`] on R's main thread.
    ///
    /// The mode string describes the already open file. Only the options
    /// passed to [`OpenOptions::open`] control creation and truncation.
    /// Invalid flag combinations and filesystem errors pass through as
    /// [`io::Error`].
    pub fn open(&self, path: impl AsRef<Path>) -> io::Result<RConnectionIo<File>> {
        let path = path.as_ref();
        let file = OpenOptions::new()
            .read(self.read)
            .write(self.write)
            .append(self.append)
            .truncate(self.truncate)
            .create(self.create)
            .create_new(self.create_new)
            .open(path)?;
        let mode = match (self.read, self.can_write(), self.append) {
            (true, _, true) => "ab+",
            (false, _, true) => "ab",
            (true, true, _) if self.truncate || self.create_new => "wb+",
            (true, true, _) => "rb+",
            (true, false, _) => "rb",
            (false, _, _) => "wb",
        };
        Ok(RConnectionIo::new(file)
            .description(path.to_string_lossy())
            .mode(mode)
            .can_read(self.can_read())
            .can_write(self.can_write()))
    }
}
