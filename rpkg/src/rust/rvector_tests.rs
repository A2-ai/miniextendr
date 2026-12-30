//! Rooted, type-directed access to R vectors (#2391).
use crate::factor_tests::Color;
use crate::match_arg_tests::Mode;
use miniextendr_api::{MatchArg, RMatrix, RObject, RString, RVector, SexpError, miniextendr};

type Doubles = RVector<f64>;

#[miniextendr(noexport)]
pub fn rvector_read(x: Doubles, index: usize) -> Result<f64, SexpError> {
    x.get(index)
}

#[miniextendr(noexport)]
pub fn rvector_copy(x: RVector<f64>, start: usize, end: usize) -> Result<RVector<f64>, SexpError> {
    x.try_copy_to_r(start..end)
}

#[miniextendr(noexport)]
pub fn rvector_owned(x: RVector<f64>) -> Result<Vec<f64>, SexpError> {
    x.try_into()
}

#[miniextendr(noexport)]
pub fn rvector_squares(x: RVector<f64>) -> Result<RVector<f64>, SexpError> {
    RVector::from_results((0..x.len()).map(|i| {
        let value = x.get(i)?;
        Ok(value * value)
    }))
}

#[miniextendr(noexport)]
pub fn rvector_map(x: RVector<f64>, scale: f64) -> RVector<f64> {
    x.map(move |value| scale * value)
}

#[miniextendr(noexport)]
pub fn rvector_zip_sub(x: RVector<f64>, y: RVector<f64>) -> Result<RVector<f64>, SexpError> {
    x.zip_map(&y, |a, b| a - b)
}

#[miniextendr(noexport)]
pub fn rvector_dot(x: RVector<f64>, y: RVector<f64>) -> Result<f64, SexpError> {
    x.try_zip_fold(&y, 0.0, |sum, a, b| Ok(sum + a * b))
}

#[miniextendr(noexport)]
pub fn rvector_nullable_sqrt(x: RVector<Option<f64>>) -> RVector<Option<f64>> {
    x.map(|v| v.map(f64::sqrt))
}

#[miniextendr(noexport)]
pub fn rvector_nullable_sum(
    x: RVector<Option<f64>>,
    y: RVector<Option<f64>>,
) -> Result<RVector<Option<f64>>, SexpError> {
    x.zip_map(&y, |a, b| a.zip(b).map(|(a, b)| a + b))
}

#[miniextendr(noexport)]
pub fn rvector_nullable_id(x: Option<RVector<Option<i32>>>) -> Option<RVector<Option<i32>>> {
    x.map(|v| v.map(std::convert::identity))
}

#[miniextendr(noexport)]
pub fn rmatrix_nullable_sqrt(x: Option<RMatrix<Option<f64>>>) -> Option<RMatrix<Option<f64>>> {
    x.map(|m| m.map(|v| v.map(f64::sqrt)))
}

#[miniextendr(noexport)]
pub fn rvector_return(x: RVector<i32>) -> RVector<i32> {
    x
}

#[miniextendr(noexport)]
pub fn rvector_child(x: RVector<RObject>, i: usize) -> Result<RObject, SexpError> {
    let child = x.get(i)?;
    drop(x);
    unsafe { miniextendr_api::sys::R_gc() };
    Ok(child)
}

#[miniextendr(noexport)]
pub fn rvector_children(x: RVector<RObject>) -> Result<usize, SexpError> {
    let children = Vec::try_from(&x)?;
    Ok(children.iter().filter(|v| !v.is_null()).count())
}

#[miniextendr(noexport)]
pub fn rvector_color(x: RVector<Color>, index: usize) -> Result<String, SexpError> {
    Ok(x.get(index)?.to_choice().to_owned())
}

#[miniextendr(noexport)]
pub fn rvector_red_count(x: RVector<Color>) -> Result<i32, SexpError> {
    x.try_with_slice(|values| {
        i32::try_from(values.iter().filter(|v| matches!(v, Color::Red)).count()).unwrap()
    })
}

#[miniextendr(noexport)]
pub fn rvector_mode_names(x: RVector<Mode>) -> Result<Vec<String>, SexpError> {
    x.try_with_slice(|values| values.iter().map(|v| v.to_choice().to_owned()).collect())
}

#[miniextendr(noexport)]
pub fn rvector_strings(x: RVector<Option<String>>) -> Result<Vec<Option<String>>, SexpError> {
    x.try_into()
}

#[miniextendr(noexport)]
pub fn rvector_flags(x: RVector<bool>) -> Result<Vec<bool>, SexpError> {
    x.try_into()
}

#[miniextendr(noexport)]
pub fn rvector_optional_colors(
    x: RVector<Option<Color>>,
) -> Result<Vec<Option<String>>, SexpError> {
    let one_by_one = x.iter().collect::<Result<Vec<_>, _>>();
    let colors = Vec::try_from(&x)?;
    assert_eq!(one_by_one?, colors);
    Ok(colors
        .iter()
        .map(|color| color.as_ref().map(|v| v.to_choice().to_owned()))
        .collect())
}

#[miniextendr(noexport)]
pub fn rvector_optional_modes(x: RVector<Option<Mode>>) -> Result<Vec<Option<String>>, SexpError> {
    Ok(Vec::try_from(&x)?
        .iter()
        .map(|mode| mode.as_ref().map(|v| v.to_choice().to_owned()))
        .collect())
}

/// Integers as doubles, so the result shows `i32::MIN` and `NA` apart.
#[miniextendr(noexport)]
pub fn rvector_optional_integers(x: RVector<Option<i32>>) -> Result<Vec<Option<f64>>, SexpError> {
    Ok(Vec::try_from(&x)?
        .into_iter()
        .map(|value| value.map(f64::from))
        .collect())
}

/// Name what each element is, or say that there is no vector.
#[miniextendr(noexport)]
pub fn rvector_describe(x: Option<RVector<Option<f64>>>) -> Result<Vec<String>, SexpError> {
    let Some(x) = x else {
        return Ok(vec!["no vector".to_owned()]);
    };
    x.iter()
        .map(|value| {
            Ok(match value? {
                None => "missing".to_owned(),
                Some(v) if v.is_nan() => "not a number".to_owned(),
                Some(v) => v.to_string(),
            })
        })
        .collect()
}

#[miniextendr(noexport)]
pub fn rvector_complete(#[miniextendr(no_na)] x: RVector<f64>) -> usize {
    x.len()
}

/// Sum in blocks while a drop sentinel is live, so an R error in the
/// provider must unwind it.
#[miniextendr(noexport)]
pub fn rvector_guarded_sum(x: RVector<f64>) -> Result<f64, SexpError> {
    let _sentinel = crate::quoted_tests::DropSentinel;
    let mut total = 0.0;
    x.try_for_each_region(|block| {
        total += block.iter().sum::<f64>();
        Ok(())
    })?;
    Ok(total)
}

/// Write to `y` while `x` can still be read.
#[miniextendr(noexport)]
pub fn rvector_beside_slice(x: RVector<f64>, y: &mut [f64]) -> Result<f64, SexpError> {
    if let Some(first) = y.first_mut() {
        *first += 1.0;
    }
    x.get(0)
}

/// Write to `y` while a list that might hold it can still be read.
#[miniextendr(noexport)]
pub fn robject_beside_slice(y: &mut [f64], x: RObject) -> Result<usize, SexpError> {
    if let Some(first) = y.first_mut() {
        *first += 1.0;
    }
    Ok(x.vector::<RObject>()?.len())
}

#[miniextendr(noexport)]
pub fn rvector_positive(x: RVector<Option<f64>>) -> Result<RVector<Option<f64>>, SexpError> {
    x.filter(|v| v.is_some_and(|value| value > 0.0))
}

#[miniextendr(noexport)]
pub fn dataframe_positive(
    df: miniextendr_api::DataFrame,
) -> Result<miniextendr_api::DataFrame, SexpError> {
    df.filter_rows("score", |v: &Option<f64>| {
        v.is_some_and(|value| value > 0.0)
    })
}

#[miniextendr(noexport)]
pub fn rvector_update_sqrt(mut x: RVector<Option<f64>>) -> Result<RVector<Option<f64>>, SexpError> {
    x.update(|value| value.map(f64::sqrt))?;
    Ok(x)
}

#[miniextendr(noexport)]
pub fn rvector_update_upper(mut x: RVector<String>) -> Result<RVector<String>, SexpError> {
    x.update(|word| word.to_uppercase())?;
    Ok(x)
}

#[miniextendr(noexport)]
pub fn rvector_trim(
    mut x: RVector<Option<RString>>,
) -> Result<RVector<Option<RString>>, SexpError> {
    x.try_update(|value| {
        let Some(s) = value else { return Ok(None) };
        let trimmed = s.trim();
        if trimmed.len() == s.len() {
            Ok(Some(s))
        } else {
            RString::new(trimmed).map(Some)
        }
    })?;
    Ok(x)
}

#[miniextendr(noexport)]
pub fn rstring_echo(x: Option<RString>) -> Option<RString> {
    x
}

#[miniextendr(noexport)]
pub fn rstring_required(x: RString) -> RString {
    x
}

#[miniextendr(noexport)]
pub fn rvector_scan_text(x: RVector<Option<RString>>) -> Result<usize, SexpError> {
    let mut count = 0;
    x.try_for_each(|s| {
        count += usize::from(s.is_some_and(|s| s.starts_with('h')));
        Ok(())
    })?;
    Ok(count)
}

#[miniextendr(noexport)]
pub fn rvector_scan_retained(x: RVector<Option<RString>>) -> Result<usize, SexpError> {
    let mut count = 0;
    for value in x.iter() {
        count += usize::from(value?.is_some_and(|s| s.starts_with('h')));
    }
    Ok(count)
}

#[miniextendr(noexport)]
pub fn rvector_trim_scoped(
    mut x: RVector<Option<RString>>,
) -> Result<RVector<Option<RString>>, SexpError> {
    x.try_update_with(|s| Ok(s.map(|s| s.trim().into())))?;
    Ok(x)
}

#[miniextendr(noexport)]
pub fn rvector_lazy_squares(n: i32) -> Result<RVector<f64>, SexpError> {
    RVector::lazy((0..n).map(|i| f64::from(i).powi(2)))
}

#[miniextendr(noexport)]
pub fn rvector_lazy_prefix(n: usize) -> Result<RVector<Option<i32>>, SexpError> {
    RVector::lazy_prefix([Some(i32::MIN), None, Some(7)].into_iter().cycle(), n)
}

#[miniextendr(noexport)]
pub fn rvector_lazy_short() -> Result<RVector<f64>, SexpError> {
    RVector::lazy_prefix([1.0, 2.0].into_iter(), 4)
}

#[miniextendr(noexport)]
pub fn rvector_lazy_labels() -> Result<RMatrix<Option<String>>, SexpError> {
    RMatrix::lazy([2, 10], (0..).map(|i| (i != 1).then(|| format!("α{i}"))))
}

#[miniextendr(noexport)]
pub fn rvector_lazy_children() -> Result<RVector<RObject>, SexpError> {
    use miniextendr_api::{IntoR, SEXP, TryFromSexp};
    RVector::try_lazy(
        (0..20).map(|i| RObject::try_from_sexp(if i == 1 { SEXP::nil() } else { i.into_sexp() })),
    )
}

#[miniextendr(noexport)]
pub fn rvector_lazy_errors() -> Result<RVector<f64>, SexpError> {
    RVector::try_lazy(
        [
            Ok(1.0),
            Err("invalid second"),
            Ok(3.0),
            Err("invalid fourth"),
        ]
        .into_iter(),
    )
}

#[miniextendr(noexport)]
pub fn rvector_project(x: RVector<f64>, step: usize, n: usize) -> Result<RVector<f64>, SexpError> {
    if step == 0 {
        return Err("step must be positive".into());
    }
    x.project(|i| i.rev().step_by(step).take(n))
}

#[miniextendr(noexport, coerce)]
pub fn rvector_coerce_real(x: RVector<Option<f64>>) -> RVector<Option<f64>> {
    x
}

#[miniextendr(noexport)]
pub fn rvector_coerce_integer(
    #[miniextendr(coerce)] x: RVector<Option<i32>>,
) -> RVector<Option<i32>> {
    x
}

#[miniextendr(noexport)]
pub fn rvector_coerce_flag(#[miniextendr(coerce)] x: RVector<bool>) -> RVector<bool> {
    x
}

#[miniextendr(noexport)]
pub fn rvector_coerce_missing(
    #[miniextendr(coerce)] x: miniextendr_api::Missing<RVector<Option<bool>>>,
) -> Option<RVector<Option<bool>>> {
    x.into_option()
}

#[miniextendr(noexport)]
pub fn rvector_coerce_present(#[miniextendr(coerce, no_na)] x: RVector<i32>) -> RVector<i32> {
    x
}

#[miniextendr(noexport)]
pub fn rvector_coerce_beside_slice(
    #[miniextendr(coerce)] x: RVector<f64>,
    y: &mut [i32],
) -> Result<f64, SexpError> {
    if let Some(first) = y.first_mut() {
        *first = 42;
    }
    x.get(0)
}
