//! Test: what a vctrs constructor may return with and without `kind` and
//! `base` in the attribute.

use miniextendr_api::{IntoList, IntoR, List, PreferList, SEXP, VctrsBase, VctrsPayload, miniextendr};

// The type decides, through an alias, a `Result` of an alias, a newtype of the
// vector or of its element, and a borrowed return.
type Counts = Vec<i32>;
type Fallible<T> = Result<T, String>;

#[derive(IntoR)]
struct Celsius(f64);

#[derive(IntoR)]
struct Readings(Vec<f64>);

struct Aliased;
#[miniextendr(vctrs)]
impl Aliased {
    pub fn new(values: Vec<i32>) -> Fallible<Counts> {
        Ok(values)
    }
}

struct Element;
#[miniextendr(vctrs(abbr = "C"))]
impl Element {
    pub fn new(values: Vec<f64>) -> Vec<Celsius> {
        values.into_iter().map(Celsius).collect()
    }
}

struct Whole;
#[miniextendr(vctrs)]
impl Whole {
    pub fn new(values: Vec<f64>) -> Option<Readings> {
        Some(Readings(values))
    }
}

struct Borrowed;
#[miniextendr(vctrs)]
impl Borrowed {
    pub fn new<'a>(values: &'a [f64]) -> &'a [f64] {
        values
    }
}

struct Borrowing<'a>(&'a str);
#[miniextendr(vctrs)]
impl<'a> Borrowing<'a> {
    pub fn new(values: &[f64]) -> std::borrow::Cow<'_, [f64]> {
        values.into()
    }
}

// A list of vectors and a struct of fields.
struct Lists;
#[miniextendr(vctrs)]
impl Lists {
    pub fn new(values: Vec<i32>) -> Vec<Option<Vec<i32>>> {
        vec![Some(values), None]
    }
}

#[derive(IntoList, PreferList)]
struct Fraction {
    n: Vec<i32>,
    d: Vec<i32>,
}

struct Rational;
#[miniextendr(vctrs)]
impl Rational {
    pub fn new(n: Vec<i32>, d: Vec<i32>) -> Fraction {
        Fraction { n, d }
    }
}

// Several impl blocks: the one with the constructor speaks for the others,
// before or after it.
struct Split;
#[miniextendr(vctrs)]
impl Split {
    pub fn first(values: Vec<i32>) -> Option<i32> {
        values.first().copied()
    }
}
#[miniextendr(vctrs)]
impl Split {
    pub fn new(values: Vec<i32>) -> Vec<i32> {
        values
    }
}
#[miniextendr(vctrs)]
impl Split {
    pub fn total(values: Vec<i32>) -> i32 {
        values.iter().sum()
    }
}

// In one block, a marked constructor wins over `new`, which stays a function.
struct Marked;
#[miniextendr(vctrs)]
impl Marked {
    pub fn new(values: Vec<f64>) -> Vec<f64> {
        values
    }
    #[miniextendr(s3(constructor))]
    pub fn counts(values: Vec<i32>) -> Vec<i32> {
        values
    }
}
#[miniextendr(vctrs)]
impl Marked {
    pub fn total(values: Vec<i32>) -> i32 {
        values.iter().sum()
    }
}

// A type of the user's own.
struct Seconds(Vec<u32>);
impl IntoR for Seconds {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        self.0.into_iter().map(f64::from).collect::<Vec<_>>().try_into_sexp()
    }
}
impl VctrsPayload for Seconds {
    const BASE: VctrsBase = VctrsBase::Double;
}
struct Elapsed;
#[miniextendr(vctrs)]
impl Elapsed {
    pub fn new(values: Vec<i32>) -> Seconds {
        Seconds(values.into_iter().map(i32::unsigned_abs).collect())
    }
}

// The attribute decides where the type can't, and agrees where it can.
struct ByValue;
#[miniextendr(vctrs(base = "double"))]
impl ByValue {
    pub fn new(values: Vec<f64>) -> Vec<i64> {
        values.into_iter().map(|v| v as i64).collect()
    }
}

struct Opaque;
#[miniextendr(vctrs(kind = "vctr", base = "double"))]
impl Opaque {
    pub fn new(values: Vec<f64>) -> impl IntoR {
        values
    }
}

struct AnyList;
#[miniextendr(vctrs(kind = "list_of", ptype = "vctrs::new_date()"))]
impl AnyList {
    pub fn new(values: List) -> List {
        values
    }
}

struct Numeric;
#[miniextendr(vctrs(kind = "vctr", base = "numeric"))]
impl Numeric {
    pub fn new(values: Vec<f64>) -> Vec<f64> {
        values
    }
}

// A list may be a plain vctr or a record.
struct PlainList;
#[miniextendr(vctrs(kind = "vctr"))]
impl PlainList {
    pub fn new(values: Vec<i32>) -> Vec<Vec<i32>> {
        vec![values]
    }
}

// Two blocks with a constructor each compile, as they do with `base` written.
// The wrapper writer refuses them.
struct TwoConstructors;
#[miniextendr(vctrs)]
impl TwoConstructors {
    pub fn new(values: Vec<f64>) -> Vec<f64> {
        values
    }
}
#[miniextendr(vctrs)]
impl TwoConstructors {
    #[miniextendr(s3(constructor))]
    pub fn counts(values: Vec<i32>) -> Vec<i32> {
        values
    }
}

struct NoConstructor;
#[miniextendr(vctrs(kind = "vctr", base = "integer"))]
impl NoConstructor {}

fn main() {}
