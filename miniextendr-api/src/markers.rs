//! Field requirements and compile-time column checks for `#[derive(DataFrameRow)]`.
//! The row itself implements [`crate::dataframe::DataFrameRow`].

/// The datetime types `#[derive(DataFrameRow)]` stores as one column (`T`) or
/// one NA-able column (`Option<T>`) when a field spells them by crate path
/// (`jiff::Timestamp`, `time::Date`, `std::time::Duration`, …).
///
/// The derive asserts this trait for each such field, so a field whose
/// miniextendr-api feature is off names the feature to enable instead of a
/// missing `IntoR` impl. Implemented for exactly the types with `IntoR` and
/// `TryFromSexp` for `Vec<T>` and `Vec<Option<T>>`.
///
/// You should not implement this trait manually.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a datetime column type here",
    label = "a column of this type needs miniextendr-api's `jiff` or `time` feature",
    note = "enable the `jiff` feature of miniextendr-api for `jiff::Timestamp`, `jiff::Zoned`, \
            `jiff::SignedDuration` and `jiff::civil::Date`, or its `time` feature for \
            `time::OffsetDateTime`, `time::Date` and `time::Duration`; `std::time::Duration` \
            needs no feature",
    note = "a local module named `jiff` or `time` hides the crate: spell a local type \
            `self::time::Date` (or `crate::…`) to flatten it as a struct"
)]
pub trait DataFrameDateTime {}

#[cfg(feature = "jiff")]
impl DataFrameDateTime for jiff::Timestamp {}
#[cfg(feature = "jiff")]
impl DataFrameDateTime for jiff::Zoned {}
#[cfg(feature = "jiff")]
impl DataFrameDateTime for jiff::SignedDuration {}
#[cfg(feature = "jiff")]
impl DataFrameDateTime for jiff::civil::Date {}
#[cfg(feature = "time")]
impl DataFrameDateTime for time::OffsetDateTime {}
#[cfg(feature = "time")]
impl DataFrameDateTime for time::Date {}
#[cfg(feature = "time")]
impl DataFrameDateTime for time::Duration {}
impl DataFrameDateTime for std::time::Duration {}

// region: const-eval collision helper

/// Names written by one field of a derived frame. A nested prefix includes
/// its separator and is empty for `#[dataframe(flatten)]`. The shape is shared
/// by compile-time collision checks and the reader's sub-frame selection.
#[derive(Clone, Copy)]
#[doc(hidden)]
pub enum FrameColumn<'a> {
    Name(&'a str),
    Expanded(&'a str),
    Nested(&'a str, &'a [Self]),
}

impl<'a> FrameColumn<'a> {
    const fn prefix(self) -> &'a [u8] {
        match self {
            Self::Name(s) | Self::Expanded(s) | Self::Nested(s, _) => s.as_bytes(),
        }
    }

    /// Compare a pair of column paths without allocating a joined name.
    /// Descending into a nested row consumes just its prefix on the other
    /// side. An auto-expanded column reserves its positive decimal suffixes.
    const fn overlaps(self, other: Self, mut i: usize, mut j: usize) -> bool {
        let a = self.prefix();
        let b = other.prefix();
        while i < a.len() && j < b.len() {
            if a[i] != b[j] {
                return false;
            }
            i += 1;
            j += 1;
        }
        if i == a.len()
            && let Self::Nested(_, children) = self
        {
            let mut k = 0;
            while k < children.len() {
                if children[k].overlaps(other, 0, j) {
                    return true;
                }
                k += 1;
            }
            return false;
        }
        if j == b.len() && matches!(other, Self::Nested(..)) {
            return other.overlaps(self, j, i);
        }
        match (self, other) {
            (Self::Name(_), Self::Name(_)) | (Self::Expanded(_), Self::Expanded(_)) => {
                i == a.len() && j == b.len()
            }
            (Self::Expanded(_), Self::Name(_)) => i == a.len() && is_column_index(b, j),
            (Self::Name(_), Self::Expanded(_)) => j == b.len() && is_column_index(a, i),
            // An unconsumed nested prefix ends in '_', so it can neither
            // match a finished name nor be an expansion's decimal suffix.
            _ => false,
        }
    }
}

pub(crate) const fn is_column_index(name: &[u8], mut i: usize) -> bool {
    if i == name.len() || name[i] == b'0' {
        return false;
    }
    while i < name.len() {
        if !name[i].is_ascii_digit() {
            return false;
        }
        i += 1;
    }
    true
}

/// Check each unprefixed field against its siblings at the derive site.
#[doc(hidden)]
pub const fn assert_flatten_columns(columns: &[FrameColumn<'_>]) {
    let mut i = 0;
    while i < columns.len() {
        if let FrameColumn::Nested(prefix, _) = columns[i]
            && prefix.is_empty()
        {
            let mut j = 0;
            while j < columns.len() {
                assert!(
                    i == j || !columns[i].overlaps(columns[j], 0, 0),
                    "DataFrameRow column name collision: `#[dataframe(flatten)]` shares a column with a sibling. Rename the column or keep the nested field's prefix."
                );
                j += 1;
            }
        }
        i += 1;
    }
}

/// Select only the nested type's columns, even when it shares the outer namespace.
#[doc(hidden)]
pub fn is_frame_column(columns: &[FrameColumn<'_>], name: &str) -> bool {
    columns
        .iter()
        .any(|c| c.overlaps(FrameColumn::Name(name), 0, 0))
}

/// Const-eval equality check for two `&str` values (stable since Rust 1.46).
///
/// Used by [`assert_no_payload_field_collision`] inside a `const {}` block.
const fn const_str_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Compile-time assertion: no element of `fields` equals `discriminant_suffix`
/// (the inner-enum's `#[dataframe(tag)]` value).
///
/// Called from `const _: ()` blocks emitted by the outer `DataFrameRow` derive for
/// every `EnumResolvedField::Struct` nested-enum field:
///
/// ```rust,ignore
/// const _: () = ::miniextendr_api::markers::assert_no_payload_field_collision(
///     <Inner as ::miniextendr_api::dataframe::DataFrameRow>::FIELDS,
///     <Inner as ::miniextendr_api::dataframe::DataFrameRow>::TAG,
/// );
/// ```
///
/// `fields` contains the resolved column names the inner type emits directly (not prefixed).
/// `discriminant_suffix` is the inner enum's tag value (e.g. `"variant"`).
///
/// If any field name equals the discriminant suffix, the const evaluation panics with a
/// message explaining the collision and suggesting a rename.
#[doc(hidden)]
pub const fn assert_no_payload_field_collision(fields: &[&str], discriminant_suffix: &str) {
    let mut i = 0;
    while i < fields.len() {
        if const_str_eq(fields[i], discriminant_suffix) {
            panic!(
                "DataFrameRow inner-payload field collision: an inner enum payload field \
                 has the same name as the inner enum's discriminant tag. After outer prefix \
                 expansion this produces two columns with identical names, causing silent \
                 data corruption. Rename the inner payload field or add \
                 `#[dataframe(rename = \"...\")]` on it to use a different column name."
            );
        }
        i += 1;
    }
}

/// Compile-time assertion: no element of `sibling_cols` matches `concat!(base, "_", tag)`.
///
/// Called from `const _: ()` blocks emitted by the outer `DataFrameRow` derive for every
/// nested-enum struct field, complementing the parse-time B1 check in `enum_expansion.rs`
/// (which is hardcoded to the default tag `"variant"`). This assertion catches the
/// non-default-tag case at compile time.
///
/// `sibling_cols` is a slice of all flat column names produced by non-Struct sibling fields
/// in the same outer enum. `base` is the outer field name (e.g. `"kind"`). `tag` is the
/// inner enum's `#[dataframe(tag = "...")]` value, retrieved via
/// `<Inner as DataFrameRow>::TAG`.
///
/// If `tag` is empty (structs emit no discriminant column), returns immediately as a no-op.
///
/// # Call site (emitted by proc-macro)
///
/// ```rust,ignore
/// const _: () = ::miniextendr_api::markers::assert_no_sibling_field_collision(
///     &["id", "other_col", /* … */],
///     "kind",
///     <Inner as ::miniextendr_api::dataframe::DataFrameRow>::TAG,
/// );
/// ```
#[doc(hidden)]
pub const fn assert_no_sibling_field_collision(sibling_cols: &[&str], base: &str, tag: &str) {
    // Structs don't emit a discriminant column, so tag == "" → no-op.
    if tag.is_empty() {
        return;
    }
    let expected_len = base.len() + 1 + tag.len();
    let base_bytes = base.as_bytes();
    let tag_bytes = tag.as_bytes();
    let mut i = 0;
    while i < sibling_cols.len() {
        let col = sibling_cols[i].as_bytes();
        if col.len() == expected_len {
            // Check base prefix byte-by-byte.
            let mut j = 0;
            let mut base_match = true;
            while j < base_bytes.len() {
                if col[j] != base_bytes[j] {
                    base_match = false;
                    break;
                }
                j += 1;
            }
            // Check separator '_'.
            let sep_match = col[base_bytes.len()] == b'_';
            // Check tag suffix byte-by-byte.
            let mut k = 0;
            let mut tag_match = true;
            let offset = base_bytes.len() + 1;
            while k < tag_bytes.len() {
                if col[offset + k] != tag_bytes[k] {
                    tag_match = false;
                    break;
                }
                k += 1;
            }
            if base_match && sep_match && tag_match {
                panic!(
                    "DataFrameRow B1 sibling-collision: a sibling field in the outer enum \
                     produces a column name that collides with the discriminant column emitted \
                     by a nested inner enum. Rename the sibling field or use \
                     `#[dataframe(tag = \"...\")]` on the inner enum to choose a different \
                     discriminant column name."
                );
            }
        }
        i += 1;
    }
}
// endregion

// region: Coercion marker traits

/// Marker trait for types that can widen to `i32` without loss.
///
/// Manually implemented for specific types to avoid conflicts with identity/
/// special-case conversions. Used by blanket Coerce implementations.
pub trait WidensToI32: Into<i32> + Copy {}

/// Marker trait for types that can widen to `f64` without loss.
///
/// Manually implemented for specific types to avoid conflicts with identity/
/// special-case conversions. Used by blanket Coerce implementations.
pub trait WidensToF64: Into<f64> + Copy {}

// Explicit marker impls for widening conversions (no blanket impl to avoid conflicts)
impl WidensToI32 for i8 {}
impl WidensToI32 for i16 {}
impl WidensToI32 for u8 {}
impl WidensToI32 for u16 {}

impl WidensToF64 for f32 {}
impl WidensToF64 for i8 {}
impl WidensToF64 for i16 {}
impl WidensToF64 for i32 {}
impl WidensToF64 for u8 {}
impl WidensToF64 for u16 {}
impl WidensToF64 for u32 {}
// endregion

#[cfg(test)]
mod tests;
