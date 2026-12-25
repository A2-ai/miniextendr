//! Scans for replayable numeric storage. These are deliberately not data-trait
//! defaults: a stream or custom provider may not support speculative reads.
use super::Sortedness;
use crate::IsNA;
use std::cmp::Ordering;

// R's No_NA and na.rm count ordinary NaNs too. Extrema without na.rm must
// distinguish them from NA, including NA quieted by floating-point arithmetic.
pub(super) trait Numeric: IsNA + PartialOrd {
    fn missing(self) -> bool;
}
impl Numeric for i32 {
    fn missing(self) -> bool {
        self.is_na()
    }
}
impl Numeric for f64 {
    fn missing(self) -> bool {
        self.is_nan()
    }
}

pub(super) fn no_na<T: Numeric>(mut values: impl Iterator<Item = T>) -> bool {
    !values.any(T::missing)
}

pub(super) fn sorted<T: Numeric>(values: impl Iterator<Item = T>) -> Option<Sortedness> {
    let mut previous = None;
    let mut direction = Ordering::Equal;
    for value in values {
        if value.missing() {
            return None;
        }
        if let Some(last) = previous {
            let step = value.partial_cmp(&last)?;
            if step != Ordering::Equal {
                if direction != Ordering::Equal && direction != step {
                    return Some(Sortedness::KnownUnsorted);
                }
                direction = step;
            }
        }
        previous = Some(value);
    }
    Some(if direction == Ordering::Less {
        Sortedness::Decreasing
    } else {
        Sortedness::Increasing
    })
}

pub(super) fn integer_sum(values: impl Iterator<Item = i32>, na_rm: bool) -> Option<i64> {
    let mut sum = 0_i64;
    for value in values {
        if value.is_na() {
            if na_rm {
                continue;
            }
            return None; // R supplies the typed missing result.
        }
        sum = sum.checked_add(i64::from(value))?;
    }
    Some(sum)
}

// Match rmin/rmax: NA wins over any NaN, otherwise keep the first tie
// (including the sign of zero). No value left? Let R issue its usual warning.
pub(super) fn extreme<T: Numeric>(
    mut values: impl Iterator<Item = T>,
    na_rm: bool,
    pick: Ordering,
) -> Option<T> {
    // Keep a plain T in the scan. Empty or entirely removed input falls back to R.
    let mut best = if na_rm {
        values.find(|x| !x.missing())?
    } else {
        values.next()?
    };
    if !na_rm && best.is_na() {
        return Some(best);
    }
    for value in values {
        if value.missing() {
            if na_rm {
                continue;
            }
            if value.is_na() {
                return Some(value);
            }
            best = value;
        } else if match pick {
            Ordering::Less => value < best,
            _ => value > best,
        } {
            best = value;
        }
    }
    Some(best)
}

// Keep the iterator inside a single owner borrow even for a projected field.
macro_rules! numeric_summaries {
    (@scan $this:ident, slice, $op:ident $(, $arg:expr)*) => {
        $this.with_slice(|source| {
            super::summary::$op((0..source.len()).map(|i| source.get(i)) $(, $arg)*)
        })
    };
    (@scan $this:ident, ($owner:ident => $iter:expr), $op:ident $(, $arg:expr)*) => {{
        let $owner = $this;
        super::summary::$op($iter $(, $arg)*)
    }};
    (AltIntegerData, $source:tt) => {
        numeric_summaries!(@common i32, $source);
        fn sum(&self, na_rm: bool) -> Option<i64> {
            numeric_summaries!(@scan self, $source, integer_sum, na_rm)
        }
    };
    (AltRealData, $source:tt) => {
        // R's rsum uses LDOUBLE, not necessarily f64. Let it read regions.
        numeric_summaries!(@common f64, $source);
    };
    (AltRawData, $source:tt) => {};
    (AltComplexData, $source:tt) => {};
    (@common $ty:ty, $source:tt) => {
        fn is_sorted(&self) -> Option<super::Sortedness> {
            numeric_summaries!(@scan self, $source, sorted)
        }
        fn no_na(&self) -> Option<bool> {
            Some(numeric_summaries!(@scan self, $source, no_na))
        }
        fn min(&self, na_rm: bool) -> Option<$ty> {
            numeric_summaries!(@scan self, $source, extreme, na_rm, std::cmp::Ordering::Less)
        }
        fn max(&self, na_rm: bool) -> Option<$ty> {
            numeric_summaries!(@scan self, $source, extreme, na_rm, std::cmp::Ordering::Greater)
        }
    };
}
