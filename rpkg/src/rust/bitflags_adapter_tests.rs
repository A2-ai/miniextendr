//! Bitflags adapter tests
use miniextendr_api::bitflags_impl::{
    RFlags, flags_from_i32_strict, flags_from_i32_truncate, flags_to_i32,
};
use miniextendr_api::miniextendr;

miniextendr_api::bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Perms: u32 {
        const READ    = 0b001;
        const WRITE   = 0b010;
        const EXECUTE = 0b100;
    }
}

/// Test RFlags roundtrip through R.
/// @param flags Permission flags as RFlags wrapper.
#[miniextendr]
pub fn bitflags_roundtrip(flags: RFlags<Perms>) -> RFlags<Perms> {
    flags
}

/// Test strict conversion from integer to flags, rejecting unknown bits.
/// @param value Integer bitmask to convert.
#[miniextendr]
pub fn bitflags_from_strict(value: i32) -> Option<i32> {
    let f: Option<Perms> = flags_from_i32_strict(value);
    f.and_then(flags_to_i32)
}

/// Test truncating conversion from integer to flags, ignoring unknown bits.
/// @param value Integer bitmask to convert.
#[miniextendr]
pub fn bitflags_from_truncate(value: i32) -> i32 {
    let f: Perms = flags_from_i32_truncate(value);
    flags_to_i32(f).unwrap()
}

/// Test checking the READ flag on a permission set.
/// @param flags Permission flags as RFlags wrapper.
#[miniextendr]
pub fn bitflags_has_read(flags: RFlags<Perms>) -> bool {
    flags.contains(Perms::READ)
}

/// Test checking the WRITE flag on a permission set.
/// @param flags Permission flags as RFlags wrapper.
#[miniextendr]
pub fn bitflags_has_write(flags: RFlags<Perms>) -> bool {
    flags.contains(Perms::WRITE)
}

/// Test computing the union (bitwise OR) of two flag sets.
/// @param a First permission flags.
/// @param b Second permission flags.
#[miniextendr]
pub fn bitflags_union(a: RFlags<Perms>, b: RFlags<Perms>) -> RFlags<Perms> {
    RFlags::from(*a | *b)
}

/// Test computing the intersection (bitwise AND) of two flag sets.
/// @param a First permission flags.
/// @param b Second permission flags.
#[miniextendr]
pub fn bitflags_intersect(a: RFlags<Perms>, b: RFlags<Perms>) -> RFlags<Perms> {
    RFlags::from(*a & *b)
}

/// Test that empty flags (no bits set) convert to zero.
#[miniextendr]
pub fn bitflags_empty() -> i32 {
    flags_to_i32(Perms::empty()).unwrap()
}

/// Test that all flags combined produce the expected bitmask.
#[miniextendr]
pub fn bitflags_all() -> i32 {
    flags_to_i32(Perms::all()).unwrap()
}

/// Test checking the EXECUTE flag on a permission set.
/// @param flags Permission flags as RFlags wrapper.
#[miniextendr]
pub fn bitflags_has_execute(flags: RFlags<Perms>) -> bool {
    flags.contains(Perms::EXECUTE)
}

// region: Upstream example-derived fixtures

/// Display the Debug format of a flag set.
/// @param flags Permission flags as RFlags wrapper.
#[miniextendr]
pub fn bitflags_display(flags: RFlags<Perms>) -> String {
    format!("{:?}", *flags)
}

/// Compute the symmetric difference (XOR) of two flag sets.
/// @param a First permission flags.
/// @param b Second permission flags.
#[miniextendr]
pub fn bitflags_xor(a: RFlags<Perms>, b: RFlags<Perms>) -> RFlags<Perms> {
    RFlags::from(*a ^ *b)
}

/// Compute the complement (NOT) of a flag set (within defined bits).
/// @param flags Permission flags as RFlags wrapper.
#[miniextendr]
pub fn bitflags_complement(flags: RFlags<Perms>) -> RFlags<Perms> {
    RFlags::from(!*flags)
}

/// Get the names of all set flags as a character vector.
/// @param flags Permission flags as RFlags wrapper.
#[miniextendr]
pub fn bitflags_names(flags: RFlags<Perms>) -> Vec<String> {
    flags
        .iter_names()
        .map(|(name, _)| name.to_owned())
        .collect()
}

/// Read a flag set from the text bitflags writes: names joined by `|`.
/// @param text Flag names separated by `|`; an empty string has no flags.
#[miniextendr]
pub fn bitflags_parse(text: &str) -> Result<RFlags<Perms>, String> {
    miniextendr_api::bitflags::parser::from_str_strict(text)
        .map(RFlags)
        .map_err(|e| format!("can't read {text:?} as permissions: {e}"))
}

/// Combine flags given by name, reporting every unknown name at once.
/// @param names Character vector of flag names.
#[miniextendr]
pub fn bitflags_from_names(names: Vec<String>) -> Result<RFlags<Perms>, String> {
    let mut flags = Perms::empty();
    let mut unknown = Vec::new();
    for name in &names {
        match Perms::from_name(name) {
            Some(flag) => flags |= flag,
            None => unknown.push(format!("{name:?}")),
        }
    }
    if unknown.is_empty() {
        Ok(RFlags(flags))
    } else {
        Err(format!("unknown flags: {}", unknown.join(", ")))
    }
}

/// Count the number of flags that are set.
/// @param flags Permission flags as RFlags wrapper.
#[miniextendr]
pub fn bitflags_count(flags: RFlags<Perms>) -> i32 {
    flags.bits().count_ones() as i32
}

// endregion
