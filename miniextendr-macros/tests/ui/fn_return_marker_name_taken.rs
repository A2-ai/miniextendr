//! A return type of the user's own with the name of a miniextendr marker. The
//! macro recognises markers by name, so the error says that the name is taken
//! and how to go on. Compile-pass companion: `pass/return_marker_names.rs`.
use miniextendr_api::miniextendr;

/// One field, as the marker of that name has.
pub struct Experimental<T>(pub T);

/// Another shape than the marker's.
pub struct Defunct<T> {
    pub reason: Option<T>,
}

#[miniextendr]
pub fn whole() -> Experimental<f64> {
    Experimental(1.0)
}

#[miniextendr]
pub fn inside() -> Result<Defunct<i32>, String> {
    Ok(Defunct { reason: None })
}

/// Two type arguments, as `miniextendr_api::AsResult` has.
pub struct AsResult<T, E>(pub Vec<Result<T, E>>);

#[miniextendr]
pub fn two_arguments() -> AsResult<i32, String> {
    AsResult(Vec::new())
}

fn main() {}
