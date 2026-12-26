//! Test: invalid `#[list(...)]` uses, and `ignore` on a field.

use miniextendr_macros::{IntoList, TryFromList};

#[derive(IntoList)]
struct Unknown {
    #[list(typo)]
    x: f64,
}

#[derive(TryFromList)]
struct UnknownRead(#[list(skip_none)] f64);

#[derive(IntoList)]
struct Ignored {
    #[into_list(ignore)]
    x: f64,
}

#[derive(IntoList)]
struct Twice {
    #[list(skip, skip)]
    x: f64,
}

#[derive(TryFromList)]
struct TwiceAcrossAttributes {
    #[list(skip_read)]
    #[list(skip_read)]
    x: f64,
}

#[derive(IntoList)]
struct AlreadySkipped {
    #[list(skip, skip_write)]
    x: f64,
}

#[derive(IntoList)]
struct WithValue {
    #[list(skip = true)]
    x: f64,
}

#[derive(IntoList)]
#[list(skip)]
struct OnStruct {
    x: f64,
}

fn main() {}
