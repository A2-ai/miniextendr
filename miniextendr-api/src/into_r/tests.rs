use super::IntoR;
use crate::condition::RConditionData;

thread_local! {
    pub(super) static STRING_LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(not(miri))]
#[test]
fn string_runs_intern_once_even_across_collections() {
    use crate::{OwnedProtect, SexpExt, TryFromSexp};

    crate::tests::with_r_thread(|| {
        let first = String::from("mélange");
        let copy = first.clone();
        let text = Some(first.as_str());
        let values = [text, text, Some(copy.as_str()), None, text, Some(""), text];
        let iter = values
            .into_iter()
            .inspect(|_| unsafe { crate::sys::R_gc() });
        STRING_LOOKUPS.set(0);
        let result = unsafe { OwnedProtect::new(super::opt_str_iter_to_strsxp(iter)) };
        // The missing value and blank each break a run without interning.
        assert_eq!(STRING_LOOKUPS.get(), 3);
        assert_eq!(
            Vec::<Option<String>>::try_from_sexp(result.get()).unwrap(),
            values.map(|s| s.map(str::to_owned))
        );

        STRING_LOOKUPS.set(0);
        let repeated = vec![first.as_str(); 5_000];
        let result = unsafe { OwnedProtect::new(repeated.into_sexp_unchecked()) };
        assert_eq!(STRING_LOOKUPS.get(), 1);
        assert_eq!(result.get().len(), 5_000);
    });
}

struct Fallible;

/// A refusal with only a message.
#[derive(Debug, PartialEq)]
struct SliceError(&'static str);

impl RConditionData for SliceError {
    fn message(&self) -> String {
        self.0.to_owned()
    }
}

impl IntoR for &[Fallible] {
    type Error = SliceError;

    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Err(SliceError("checked slice error"))
    }

    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        Err(SliceError("unchecked slice error"))
    }
}

#[test]
fn optional_references_forward_both_fallible_paths() {
    #[derive(Clone, Copy)]
    struct RefValue;

    impl IntoR for RefValue {
        type Error = SliceError;

        fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
            Err(SliceError("checked reference"))
        }

        unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
            Err(SliceError("unchecked reference"))
        }
    }

    assert_eq!(
        Some(&RefValue).try_into_sexp().unwrap_err(),
        SliceError("checked reference")
    );
    // The test conversion performs no R calls.
    assert_eq!(
        unsafe { Some(&RefValue).try_into_sexp_unchecked() }.unwrap_err(),
        SliceError("unchecked reference")
    );
}

#[test]
fn array_forwards_slice_errors_without_panicking() {
    assert_eq!(
        [Fallible].try_into_sexp().unwrap_err(),
        SliceError("checked slice error")
    );
    // The test slice conversion performs no R calls.
    assert_eq!(
        unsafe { [Fallible].try_into_sexp_unchecked() }.unwrap_err(),
        SliceError("unchecked slice error")
    );
    assert_eq!(
        Some([Fallible]).try_into_sexp().unwrap_err(),
        SliceError("checked slice error")
    );
    assert_eq!(
        unsafe { Some([Fallible]).try_into_sexp_unchecked() }.unwrap_err(),
        SliceError("unchecked slice error")
    );
}
