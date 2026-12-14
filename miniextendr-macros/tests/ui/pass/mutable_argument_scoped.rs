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

type Nested<'a> = Option<Vec<Vec<&'a mut i32>>>;
type Pair<'a> = (&'a mut i32, &'a i32);
type Owned = Vec<String>;

#[miniextendr]
pub fn aliases(pair: Pair<'_>, rows: Nested<'_>, values: Box<[&[i32]]>, owned: Owned) {
    *pair.0 = *pair.1;
    let _ = (rows, values);
    fn keep<T: 'static>(_: T) {}
    keep(owned);
}

fn main() {}
