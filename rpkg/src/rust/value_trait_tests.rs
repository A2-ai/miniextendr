//! Conversion traits a package implements for its own value types:
//! `AtomicElement` (an element of a named atomic vector) and `MaybeNa` (a
//! value `NonNa` can check).

use miniextendr_api::condition::RError;
use miniextendr_api::from_r::{SexpError, TryFromSexp};
use miniextendr_api::named_vector::AtomicElement;
use miniextendr_api::{AsNamedVector, IntoR, MaybeNa, NonNa, SEXP, miniextendr};

// region: AtomicElement

/// A school grade, a letter in R.
#[derive(Clone, Copy)]
pub enum Grade {
    A,
    B,
    C,
}

/// A vector of grades is a character vector of letters.
impl AtomicElement for Grade {
    fn vec_to_sexp(values: Vec<Self>) -> SEXP {
        values
            .into_iter()
            .map(|grade| match grade {
                Grade::A => "A",
                Grade::B => "B",
                Grade::C => "C",
            })
            .collect::<Vec<_>>()
            .into_sexp()
    }

    fn vec_from_sexp(sexp: SEXP) -> Result<Vec<Self>, SexpError> {
        Vec::<String>::try_from_sexp(sexp)?
            .into_iter()
            .map(|letter| match letter.as_str() {
                "A" => Ok(Grade::A),
                "B" => Ok(Grade::B),
                "C" => Ok(Grade::C),
                _ => Err(SexpError::InvalidValue(format!(
                    "{letter:?} is not a grade"
                ))),
            })
            .collect()
    }
}

/// Raise every grade by one letter and name it after its student.
/// @param grades Character vector of `"A"`, `"B"` or `"C"`.
/// @param students Character vector of names, one per grade.
#[miniextendr]
pub fn value_trait_raise_grades(
    grades: SEXP,
    students: Vec<String>,
) -> Result<AsNamedVector<Vec<(String, Grade)>>, RError> {
    let raised = Grade::vec_from_sexp(grades)?
        .into_iter()
        .map(|grade| match grade {
            Grade::A | Grade::B => Grade::A,
            Grade::C => Grade::B,
        });
    Ok(AsNamedVector(students.into_iter().zip(raised).collect()))
}

// endregion

// region: MaybeNa

/// A closed interval, missing when either end is.
struct Interval {
    low: f64,
    high: f64,
}

impl MaybeNa for Interval {
    fn has_na(&self) -> bool {
        [self.low, self.high].has_na()
    }
}

/// Width of an interval, `NA` when either end is missing.
/// @param low,high Ends of the interval.
#[miniextendr]
pub fn value_trait_interval_width(low: f64, high: f64) -> Option<f64> {
    NonNa::new(Interval { low, high }).map(|interval| interval.high - interval.low)
}

// endregion
