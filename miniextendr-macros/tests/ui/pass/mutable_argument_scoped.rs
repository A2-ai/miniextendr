//! Valid call-scoped mutable arguments retain native conversion behavior.
use miniextendr_api::{Nullable, miniextendr};

#[miniextendr]
pub fn resize<'a>(x: &'a mut i32, y: &'a mut [i32], z: Nullable<&'a mut f64>) {
    y.fill(*x);
    if let Some(value) = z.0 {
        *value = f64::from(*x);
    }
}

#[miniextendr]
pub fn set_all(values: Vec<Option<&mut [u8]>>) {
    for value in values.into_iter().flatten() {
        value.fill(7);
    }
}

fn main() {}
