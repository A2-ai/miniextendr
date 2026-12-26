//! Compile-pass test: the list, `ExternalPtr` and preference derives ask of a
//! field type only the conversion that field needs. `Opaque` implements
//! nothing; `DefaultOnly` implements only the `Default` a
//! `TryFromList` field that is not read is filled with.

#![allow(dead_code)]

use std::rc::Rc;

use miniextendr_api::externalptr::RSidecar;
use miniextendr_api::{ExternalPtr, IntoList, IntoR, PreferList, TryFromList, TryFromSexp};

/// Implements nothing.
struct Opaque(Rc<i32>);

/// Converts both ways and does nothing else.
#[derive(IntoR, TryFromSexp)]
struct Col(f64);

#[derive(Default)]
struct DefaultOnly(Rc<i32>);

#[derive(IntoList, PreferList)]
struct Out {
    a: i32,
    c: Col,
    #[list(skip)]
    skipped: Opaque,
}

#[derive(TryFromList)]
struct In {
    a: i32,
    c: Col,
    #[list(skip)]
    skipped: DefaultOnly,
}

/// Writes and does nothing else, apart from the `Default` a field that is not
/// read is filled with.
#[derive(Default, IntoR)]
struct WriteOnly(f64);

/// Reads and does nothing else: no `Default`, no `IntoR`.
#[derive(TryFromSexp)]
struct ReadOnly(f64);

#[derive(IntoList, TryFromList)]
struct Directions {
    #[list(skip)]
    neither: DefaultOnly,
    #[list(skip_read)]
    written: WriteOnly,
    #[list(skip_write)]
    read: ReadOnly,
}

#[derive(IntoList, TryFromList)]
struct TupleDirections(
    #[list(skip_read, skip_write)] DefaultOnly,
    #[list(skip_read)] WriteOnly,
    #[list(skip_write)] ReadOnly,
);

/// A type parameter gets only the bounds its directions need.
#[derive(IntoList, TryFromList)]
struct Generic<N, W, R> {
    #[list(skip)]
    neither: N,
    #[list(skip_read)]
    written: W,
    #[list(skip_write)]
    read: R,
}

#[derive(IntoList, TryFromList)]
struct GenericTuple<T>(T, Vec<i32>);

/// One derive on its own takes the option of the other direction too.
#[derive(IntoList)]
struct WriterOnly {
    #[list(skip_read)]
    written: Col,
    #[list(skip_write)]
    read: Opaque,
}

#[derive(TryFromList)]
struct ReaderOnly {
    #[list(skip_read)]
    written: DefaultOnly,
    #[list(skip_write)]
    read: ReadOnly,
}

/// Neither `Send`, `Clone` nor `Debug`.
#[derive(ExternalPtr)]
#[externalptr(env)]
struct Handle {
    opaque: Opaque,
    #[r_data]
    _r: RSidecar,
    #[r_data]
    count: i32,
    #[r_data]
    name: String,
}

fn both_ways<T: miniextendr_api::list::IntoList + miniextendr_api::list::TryFromList>() {}

fn main() {
    both_ways::<Directions>();
    both_ways::<TupleDirections>();
    both_ways::<Generic<DefaultOnly, WriteOnly, ReadOnly>>();
    both_ways::<GenericTuple<f64>>();
}
