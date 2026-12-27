//! Cow borrows need roots; raw conversions and trait results must own data.
use crate::r_test_utils;

use miniextendr_api::gc_protect::{OwnedProtect, ProtectScope};
use miniextendr_api::{ExternalPtr, IntoR, SEXP, SexpExt, TryFromRoot, TryFromSexp, miniextendr};
use std::borrow::Cow;

#[test]
fn native_cow_borrows_the_root_and_detaches_before_mutation() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let root = scope.protect(vec![1i32, 2, 3].into_sexp());
        let mut cow: Cow<'_, [i32]> = Cow::try_from_root(root).unwrap();
        assert!(matches!(cow, Cow::Borrowed(_)));
        assert_eq!(cow.as_ptr(), root.get().as_slice::<i32>().as_ptr());
        cow.to_mut()[0] = 9;
        assert!(matches!(cow, Cow::Owned(_)));
        assert_eq!(root.get().as_slice::<i32>(), &[1, 2, 3]);
        assert_eq!(cow.as_ref(), &[9, 2, 3]);
    });
}

#[test]
fn raw_cow_can_outlive_its_source_and_has_no_native_borrow() {
    r_test_utils::with_r_thread(|| unsafe {
        let cow: Cow<'static, [i32]> = {
            let source = OwnedProtect::new(vec![4i32, 5, 6].into_sexp());
            Cow::try_from_sexp(source.get()).unwrap()
        };
        assert!(matches!(cow, Cow::Owned(_)));
        miniextendr_api::sys::R_gc();
        assert_eq!(cow.as_ref(), &[4, 5, 6]);
        assert_eq!(<Cow<'_, [i32]> as TryFromSexp>::NATIVE_BORROW, None);
        assert_eq!(
            <Cow<'_, [i32]> as TryFromRoot<'_>>::NATIVE_BORROW,
            <&[i32] as TryFromSexp>::NATIVE_BORROW,
        );
    });
}

#[test]
fn rooted_and_owned_character_cows_keep_the_same_na_semantics() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let source = scope.protect(vec![Some("hello"), None, Some("")].into_sexp());
        let borrowed: Vec<Cow<'_, str>> = Vec::try_from_root(source).unwrap();
        assert!(borrowed.iter().all(|v| matches!(v, Cow::Borrowed(_))));
        assert_eq!(borrowed, ["hello", "", ""]);
        let optional: Vec<Option<Cow<'_, str>>> = Vec::try_from_root(source).unwrap();
        assert!(optional[1].is_none());
        assert!(matches!(optional[0], Some(Cow::Borrowed("hello"))));
        let owned: Vec<Option<Cow<'static, str>>> =
            TryFromSexp::try_from_sexp(source.get()).unwrap();
        assert_eq!(owned, optional);
        assert!(owned.iter().flatten().all(|v| matches!(v, Cow::Owned(_))));

        let scalar = scope.protect("scalar".into_sexp());
        let borrowed: Cow<'_, str> = Cow::try_from_root(scalar).unwrap();
        let owned: Cow<'static, str> = Cow::try_from_sexp(scalar.get()).unwrap();
        assert!(matches!(borrowed, Cow::Borrowed("scalar")));
        assert!(matches!(owned, Cow::Owned(_)));
        assert_eq!(owned, borrowed);

        let wrong_type = scope.protect(1i32.into_sexp());
        assert!(<Cow<'_, str>>::try_from_root(wrong_type).is_err());
        assert!(<Vec<Cow<'_, str>>>::try_from_root(wrong_type).is_err());
        assert!(<Vec<Option<Cow<'_, str>>>>::try_from_root(wrong_type).is_err());
    });
}

#[test]
fn optional_character_cow_reads_missing_values_as_none() {
    r_test_utils::with_r_thread(|| unsafe {
        type Owned = Option<Cow<'static, str>>;
        let scope = ProtectScope::new();
        for (input, expected) in [
            (
                "h\u{e9}llo \u{2603}".into_sexp(),
                Some("h\u{e9}llo \u{2603}"),
            ),
            ("".into_sexp(), Some("")),
            (vec![None::<&str>].into_sexp(), None),
            (vec![None::<bool>].into_sexp(), None),
            (SEXP::nil(), None),
        ] {
            let root = scope.protect(input);
            let borrowed: Option<Cow<'_, str>> = Option::try_from_root(root).unwrap();
            assert_eq!(borrowed.as_deref(), expected);
            assert!(!matches!(borrowed, Some(Cow::Owned(_))));
            for owned in [
                Owned::try_from_sexp(root.get()).unwrap(),
                Owned::try_from_sexp_unchecked(root.get()).unwrap(),
            ] {
                assert_eq!(owned.as_deref(), expected);
                assert!(!matches!(owned, Some(Cow::Borrowed(_))));
            }
        }

        for refused in [
            vec!["one", "two"].into_sexp(),
            Vec::<String>::new().into_sexp(),
            1i32.into_sexp(),
        ] {
            let root = scope.protect(refused);
            let expected = Option::<String>::try_from_sexp(root.get())
                .unwrap_err()
                .to_string();
            let owned = Owned::try_from_sexp(root.get()).unwrap_err();
            assert_eq!(owned.to_string(), expected);
            let rooted = Option::<Cow<'_, str>>::try_from_root(root).unwrap_err();
            assert_eq!(rooted.to_string(), expected);
        }
    });
}

#[test]
fn optional_character_cow_returns_na_for_none() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let source = String::from("borrowed \u{e9}");
        for value in [
            Some(Cow::Borrowed(source.as_str())),
            Some(Cow::Owned("owned".to_owned())),
            Some(Cow::Borrowed("")),
            Some(Cow::Owned(String::new())),
            None,
        ] {
            for sexp in [
                value.clone().into_sexp(),
                value.clone().into_sexp_unchecked(),
                value.clone().try_into_sexp().unwrap(),
                value.clone().try_into_sexp_unchecked().unwrap(),
            ] {
                let root = scope.protect(sexp);
                assert_eq!(root.get().len(), 1);
                let element = root.get().string_elt(0);
                assert_eq!(element == SEXP::na_string(), value.is_none());
                assert_eq!(Option::<Cow<'_, str>>::try_from_root(root).unwrap(), value);
            }
        }
    });
}

#[miniextendr]
pub trait CowResult {
    fn label(&self) -> Cow<'static, str>;
    /// The argument's `Cow` arm and text, `None` for a missing value.
    fn describe(&self, text: Option<Cow<'_, str>>) -> Option<Cow<'static, str>>;
}

#[derive(ExternalPtr)]
pub struct Label;

#[miniextendr(env, noexport)]
impl CowResult for Label {
    fn label(&self) -> Cow<'static, str> {
        Cow::Owned("trait result".to_owned())
    }

    /// @param text A string, `NA` or `NULL`.
    fn describe(&self, text: Option<Cow<'_, str>>) -> Option<Cow<'static, str>> {
        text.map(|text| match text {
            Cow::Borrowed(text) => Cow::Owned(format!("borrowed {text}")),
            Cow::Owned(_) => Cow::Borrowed("owned"),
        })
    }
}

#[test]
fn trait_view_returns_owned_cow_after_releasing_the_result_root() {
    r_test_utils::with_r_thread(|| unsafe {
        let value = {
            let owner: SEXP = miniextendr_api::mx_abi::mx_wrap(__mx_wrap_Label(Label));
            let view = CowResultView::from_sexp(owner);
            view.label()
        };
        assert!(matches!(value, Cow::Owned(_)));
        miniextendr_api::sys::R_gc();
        assert_eq!(value, "trait result");
    });
}

#[test]
fn trait_view_binds_an_optional_cow_argument_to_the_shim_call() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let owner = scope.protect(miniextendr_api::mx_abi::mx_wrap(__mx_wrap_Label(Label)));
        let view = CowResultView::from_sexp(owner.get());
        assert_eq!(
            view.describe(Some(Cow::Borrowed("text"))).as_deref(),
            Some("borrowed text")
        );
        assert_eq!(
            view.describe(Some(Cow::Owned(String::new()))).as_deref(),
            Some("borrowed ")
        );
        assert_eq!(view.describe(None), None);
    });
}
