//! Numeric and string arrays of every dimension.
//!
//! Every axis has its own length, and element values count in R's
//! column-major order, so a transposed or row-major result fails.

use super::check;
use miniextendr_api::{Array0, Array1, Array2, Array3, Array4, Array5, Array6, ArrayD, IxDyn};

/// An array element numbered from 1.
trait Element: Clone {
    fn nth(n: i32) -> Self;
}

impl Element for i32 {
    fn nth(n: i32) -> Self {
        n
    }
}

impl Element for f64 {
    fn nth(n: i32) -> Self {
        f64::from(n)
    }
}

impl Element for String {
    fn nth(n: i32) -> Self {
        n.to_string()
    }
}

/// The second element is missing.
impl Element for Option<String> {
    fn nth(n: i32) -> Self {
        (n != 2).then(|| n.to_string())
    }
}

/// Position, from 1, of `index` in an array of `dims` stored by column.
fn column_major(index: &[usize], dims: &[usize]) -> i32 {
    let offset = index
        .iter()
        .zip(dims)
        .rev()
        .fold(0, |offset, (i, dim)| offset * dim + i);
    i32::try_from(offset + 1).unwrap()
}

/// Rows for arrays of `$elem`, whose first `n` values are the R expression
/// `$values(n)`.
macro_rules! array_rows {
    ($checks:ident, $elem:ty, $values:expr) => {{
        let values = $values;
        let src = |dims: &[usize]| {
            let axes: Vec<String> = dims.iter().map(|d| format!("{d}L")).collect();
            format!(
                "array({}, c({}))",
                values(dims.iter().product::<usize>()),
                axes.join(", ")
            )
        };
        let nth = <$elem as Element>::nth;

        // No axis and one axis have no `dim`.
        $checks.both(&values(1), Array0::<$elem>::from_elem((), nth(1)));
        $checks.both(
            &values(3),
            Array1::<$elem>::from_shape_fn(3, |i| nth(column_major(&[i], &[3]))),
        );
        $checks.both(&values(0), Array1::<$elem>::from_vec(vec![]));

        $checks.both(
            &src(&[2, 3]),
            Array2::<$elem>::from_shape_fn((2, 3), |(a, b)| nth(column_major(&[a, b], &[2, 3]))),
        );
        $checks.both(
            &src(&[2, 3, 4]),
            Array3::<$elem>::from_shape_fn((2, 3, 4), |(a, b, c)| {
                nth(column_major(&[a, b, c], &[2, 3, 4]))
            }),
        );
        $checks.both(
            &src(&[2, 3, 4, 5]),
            Array4::<$elem>::from_shape_fn((2, 3, 4, 5), |(a, b, c, d)| {
                nth(column_major(&[a, b, c, d], &[2, 3, 4, 5]))
            }),
        );
        $checks.both(
            &src(&[2, 3, 4, 5, 1]),
            Array5::<$elem>::from_shape_fn((2, 3, 4, 5, 1), |(a, b, c, d, e)| {
                nth(column_major(&[a, b, c, d, e], &[2, 3, 4, 5, 1]))
            }),
        );
        $checks.both(
            &src(&[2, 3, 4, 5, 1, 2]),
            Array6::<$elem>::from_shape_fn((2, 3, 4, 5, 1, 2), |(a, b, c, d, e, f)| {
                nth(column_major(&[a, b, c, d, e, f], &[2, 3, 4, 5, 1, 2]))
            }),
        );
        $checks.both(
            &src(&[3, 2, 4]),
            ArrayD::<$elem>::from_shape_fn(IxDyn(&[3, 2, 4]), |ix| {
                nth(column_major(&[ix[0], ix[1], ix[2]], &[3, 2, 4]))
            }),
        );

        // An empty axis keeps its place.
        let empty = |dims: &str| format!("array({}, c({dims}))", values(0));
        $checks.both(
            &empty("0L, 3L"),
            Array2::<$elem>::from_shape_vec((0, 3), vec![]).unwrap(),
        );
        $checks.both(
            &empty("2L, 0L, 3L"),
            Array3::<$elem>::from_shape_vec((2, 0, 3), vec![]).unwrap(),
        );

        // The number of axes has to match; a plain vector is one column.
        $checks.reads(
            &values(3),
            &Array2::<$elem>::from_shape_fn((3, 1), |(a, _)| nth(column_major(&[a], &[3]))),
        );
        let matrix = src(&[2, 3]);
        $checks.refuses::<Array0<$elem>>(&values(3), "length mismatch: expected 1, got 3");
        $checks.refuses::<Array2<$elem>>(&src(&[2, 3, 4]), "length mismatch: expected 2, got 3");
        $checks.refuses::<Array3<$elem>>(&matrix, "length mismatch: expected 3, got 2");
        $checks.refuses::<Array4<$elem>>(&matrix, "length mismatch: expected 4, got 2");
        $checks.refuses::<Array5<$elem>>(&matrix, "length mismatch: expected 5, got 2");
        $checks.refuses::<Array6<$elem>>(&matrix, "length mismatch: expected 6, got 2");

        // Shared arrays and views only go from Rust to R. The reversed axes
        // give a view whose memory order is not R's.
        let two =
            Array2::<$elem>::from_shape_fn((2, 3), |(a, b)| nth(column_major(&[a, b], &[2, 3])));
        let three = Array3::<$elem>::from_shape_fn((2, 3, 4), |(a, b, c)| {
            nth(column_major(&[a, b, c], &[2, 3, 4]))
        });
        let one = Array1::<$elem>::from_shape_fn(3, |i| nth(column_major(&[i], &[3])));
        $checks.returns(one.view(), &values(3));
        $checks.returns(one.to_shared(), &values(3));
        $checks.returns(two.view(), &matrix);
        $checks.returns(two.t(), &format!("t({matrix})"));
        $checks.returns(two.to_shared(), &matrix);
        $checks.returns(three.view(), &src(&[2, 3, 4]));
        $checks.returns(three.t(), &format!("aperm({})", src(&[2, 3, 4])));
        $checks.returns(three.view().into_dyn(), &src(&[2, 3, 4]));
    }};
}

#[test]
fn integer_arrays() {
    check(|c| {
        array_rows!(c, i32, |n: usize| format!("seq_len({n}L)"));
        // NA passes through as its bit pattern.
        c.both(
            "matrix(c(NA, 2L), 1L)",
            Array2::from_shape_vec((1, 2), vec![i32::MIN, 2]).unwrap(),
        );
        c.refuses::<Array2<i32>>("matrix('a')", "type mismatch: expected INTSXP, got STRSXP");
        c.refuses::<ArrayD<i32>>("'a'", "type mismatch: expected INTSXP, got STRSXP");
    });
}

#[test]
fn double_arrays() {
    check(|c| {
        array_rows!(c, f64, |n: usize| format!("as.double(seq_len({n}L))"));
        c.refuses::<Array2<f64>>("matrix('a')", "type mismatch: expected REALSXP, got STRSXP");
    });
}

#[test]
fn string_arrays() {
    check(|c| {
        array_rows!(c, String, |n: usize| format!("as.character(seq_len({n}L))"));
        // A bare String has no missing state: `NA` reads as the empty string.
        c.reads(
            "array(NA_character_, c(1L, 1L, 1L, 1L))",
            &Array4::from_elem((1, 1, 1, 1), String::new()),
        );
        c.refuses::<Array2<String>>("matrix(1L)", "type mismatch: expected STRSXP, got INTSXP");
    });
}

#[test]
fn optional_string_arrays() {
    check(|c| {
        array_rows!(c, Option<String>, |n: usize| format!(
            "(function(x) replace(x, x == '2', NA))(as.character(seq_len({n}L)))"
        ));
        c.refuses::<Array4<Option<String>>>(
            "array(1L, c(1L, 1L, 1L, 1L))",
            "type mismatch: expected STRSXP, got INTSXP",
        );
    });
}
