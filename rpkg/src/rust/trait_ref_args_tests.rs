//! Trait methods that take a borrowed external value or the dots (#2134):
//! through each impl's R wrapper and through the trait's View, which takes
//! the external value as its R object.

use miniextendr_api::dots::Dots;
use miniextendr_api::{ExternalPtr, miniextendr};

/// A value other trait methods borrow.
#[derive(ExternalPtr)]
pub struct RefArgOther {
    value: i32,
}

#[miniextendr(env, noexport)]
impl RefArgOther {
    /// @param value Integer scalar.
    pub fn new(value: i32) -> Self {
        Self { value }
    }

    pub fn value(&self) -> i32 {
        self.value
    }
}

#[miniextendr]
pub trait RefArgs {
    fn peek(&self, other: &RefArgOther) -> i32;
    fn bump(&self, other: &mut RefArgOther, by: i32);
    fn maybe_peek(&self, other: Option<&RefArgOther>) -> i32;
    fn peek_all(&self, others: Vec<&RefArgOther>) -> i32;
    fn bump_all(&self, others: Vec<&mut RefArgOther>, by: i32);
    fn count(&self, dots: &Dots) -> i32;
}

/// A host of the borrowing trait methods.
#[derive(ExternalPtr)]
pub struct RefArgHost {
    base: i32,
}

#[miniextendr(env, noexport)]
impl RefArgHost {
    /// @param base Integer scalar.
    pub fn new(base: i32) -> Self {
        Self { base }
    }
}

#[miniextendr(env, noexport)]
impl RefArgs for RefArgHost {
    fn peek(&self, other: &RefArgOther) -> i32 {
        self.base + other.value
    }

    fn bump(&self, other: &mut RefArgOther, by: i32) {
        other.value += by;
    }

    fn maybe_peek(&self, other: Option<&RefArgOther>) -> i32 {
        other.map_or(-1, |other| self.base + other.value)
    }

    fn peek_all(&self, others: Vec<&RefArgOther>) -> i32 {
        self.base + others.iter().map(|other| other.value).sum::<i32>()
    }

    fn bump_all(&self, others: Vec<&mut RefArgOther>, by: i32) {
        for other in others {
            other.value += by;
        }
    }

    fn count(&self, dots: &Dots) -> i32 {
        i32::try_from(dots.as_list().len()).unwrap()
    }
}

#[miniextendr]
pub trait GenericRefArgs<T> {
    fn generic_peek(&self, other: &RefArgOther, extra: T) -> i32;
    fn generic_peek_all(
        &self,
        others: Vec<miniextendr_api::ExternalPtrRef<'_, RefArgOther>>,
    ) -> i32;
    fn generic_count(&self, dots: &Dots) -> i32;
}

#[miniextendr(env, noexport)]
impl GenericRefArgs<i32> for RefArgHost {
    fn generic_peek(&self, other: &RefArgOther, extra: i32) -> i32 {
        self.base + other.value + extra
    }

    fn generic_peek_all(
        &self,
        others: Vec<miniextendr_api::ExternalPtrRef<'_, RefArgOther>>,
    ) -> i32 {
        self.base + others.iter().map(|other| other.value).sum::<i32>()
    }

    fn generic_count(&self, dots: &Dots) -> i32 {
        i32::try_from(dots.as_list().len()).unwrap()
    }
}

/// A trait method that borrows its receiver's type mutably: passing the
/// receiver as the argument is a borrow conflict, not two references.
#[miniextendr]
pub trait RefArgAbsorb {
    fn absorb(&mut self, other: &mut RefArgOther);
    fn absorb_all(&mut self, others: Vec<&mut Self>);
}

#[miniextendr(env, noexport)]
impl RefArgAbsorb for RefArgOther {
    fn absorb(&mut self, other: &mut RefArgOther) {
        self.value += other.value;
        other.value = 0;
    }

    fn absorb_all(&mut self, others: Vec<&mut Self>) {
        for other in others {
            self.value += other.value;
            other.value = 0;
        }
    }
}

/// Defaults declared where `RefArgOther` is in scope and inherited by impls
/// in a module that doesn't import it: their wrappers and shims take the
/// argument's type from the method, not from the copied signature.
pub mod declared {
    use super::RefArgOther;
    use miniextendr_api::dots::Dots;
    use miniextendr_api::miniextendr;

    /// `[i32]` behind an alias: a `coerce` reference, not an external value.
    pub type Values = [i32];

    #[miniextendr]
    pub trait DefaultRefArgs {
        fn base(&self) -> i32;

        fn default_peek(&self, other: &RefArgOther) -> i32 {
            self.base() + other.value
        }

        #[miniextendr(coerce(values))]
        fn default_nullable(
            &self,
            other: miniextendr_api::Nullable<&RefArgOther>,
            values: miniextendr_api::Nullable<&Values>,
        ) -> i32 {
            self.base()
                + other.0.map_or(0, |other| other.value)
                + values.0.unwrap_or_default().iter().sum::<i32>()
        }

        fn default_peek_all(&self, others: Vec<&RefArgOther>) -> i32 {
            self.base() + others.iter().map(|other| other.value).sum::<i32>()
        }

        fn default_bump_all(&self, others: miniextendr_api::Nullable<Vec<&mut RefArgOther>>) {
            for other in others.0.into_iter().flatten() {
                other.value += 1;
            }
        }

        fn default_count(&self, dots: &Dots) -> i32 {
            i32::try_from(dots.as_list().len()).unwrap()
        }

        #[miniextendr(coerce(values))]
        fn default_total(&self, values: &Values) -> i32 {
            self.base() + values.iter().sum::<i32>()
        }
    }

    #[miniextendr]
    pub trait GenericDefaultRefArgs<T> {
        fn tag(&self, value: T) -> T;

        fn generic_default_peek(&self, other: &RefArgOther) -> i32 {
            other.value
        }

        #[miniextendr(coerce(values))]
        fn generic_default_total(&self, values: &Values) -> i32 {
            values.iter().sum()
        }
    }
}

/// The host of the inherited defaults, without `RefArgOther` in scope.
pub mod implemented {
    use super::declared::{DefaultRefArgs, GenericDefaultRefArgs};
    use miniextendr_api::{ExternalPtr, miniextendr};

    /// A host that inherits every borrowing default.
    #[derive(ExternalPtr)]
    pub struct RefArgDefaultHost {
        base: i32,
    }

    #[miniextendr(env, noexport)]
    impl RefArgDefaultHost {
        /// @param base Integer scalar.
        pub fn new(base: i32) -> Self {
            Self { base }
        }
    }

    #[miniextendr(env, noexport)]
    impl DefaultRefArgs for RefArgDefaultHost {
        fn base(&self) -> i32 {
            self.base
        }
    }

    #[miniextendr(env, noexport)]
    impl GenericDefaultRefArgs<i32> for RefArgDefaultHost {
        fn tag(&self, value: i32) -> i32 {
            value
        }
    }

    /// The inherited defaults through the trait's View.
    /// @noRd
    #[miniextendr(noexport)]
    pub fn trait_ref_args_defaults_through_view() -> Vec<i32> {
        unsafe {
            let scope = miniextendr_api::ProtectScope::new();
            let host = scope
                .protect(miniextendr_api::trait_abi::ccall::mx_wrap(
                    __mx_wrap_RefArgDefaultHost(RefArgDefaultHost { base: 10 }),
                ))
                .get();
            let other =
                scope.protect_raw(ExternalPtr::new(super::RefArgOther { value: 5 }).as_sexp());
            let others = scope
                .protect(miniextendr_api::List::from_raw_values(vec![other, other]).as_sexp())
                .get();
            let list = scope
                .protect(
                    miniextendr_api::expression::r_eval_str_global("list(1, b = 2, 3)").unwrap(),
                )
                .get();
            let view = super::declared::DefaultRefArgsView::from_sexp(host);
            vec![
                view.default_peek(other),
                view.default_count(&miniextendr_api::dots::Dots { inner: list }),
                view.default_total(&[1, 2, 3]),
                view.default_nullable(other, miniextendr_api::Nullable(Some(&[1, 2, 3]))),
                view.default_peek_all(others),
            ]
        }
    }
}

/// The trait Views pass the external value as its R object and the dots as
/// their list. A View's receiver is the trait-wrapped object; the external
/// argument is a plain `ExternalPtr`.
/// @noRd
#[miniextendr(noexport)]
pub fn trait_ref_args_through_view() -> Vec<i32> {
    unsafe {
        let scope = miniextendr_api::ProtectScope::new();
        let host = scope
            .protect(miniextendr_api::trait_abi::ccall::mx_wrap(
                __mx_wrap_RefArgHost(RefArgHost { base: 10 }),
            ))
            .get();
        let other = scope.protect_raw(ExternalPtr::new(RefArgOther { value: 5 }).as_sexp());
        let list = scope
            .protect(miniextendr_api::expression::r_eval_str_global("list(1, b = 2, 3)").unwrap())
            .get();
        let view = RefArgsView::from_sexp(host);
        let before = view.peek(other);
        view.bump(other, 2);
        let after = view.peek(other);
        let some = view.maybe_peek(other);
        let none = view.maybe_peek(miniextendr_api::SEXP::nil());
        let counted = view.count(&Dots { inner: list });
        let empty = view.count(&Dots::empty());
        let others = scope
            .protect(miniextendr_api::List::from_raw_values(vec![other]).as_sexp())
            .get();
        view.bump_all(others, 3);
        let all = view.peek_all(others);
        vec![before, after, some, none, counted, empty, all]
    }
}

/// The View passes the trait-wrapped host where the method borrows a
/// `RefArgOther`.
/// @noRd
#[miniextendr(noexport)]
pub fn trait_ref_args_view_wrong_object() -> i32 {
    unsafe {
        let scope = miniextendr_api::ProtectScope::new();
        let host = scope
            .protect(miniextendr_api::trait_abi::ccall::mx_wrap(
                __mx_wrap_RefArgHost(RefArgHost { base: 10 }),
            ))
            .get();
        RefArgsView::from_sexp(host).peek(host)
    }
}

/// The View passes a `RefArgOther` the caller still reads to a method that
/// borrows it mutably.
/// @noRd
#[miniextendr(noexport)]
pub fn trait_ref_args_view_conflict() -> i32 {
    unsafe {
        let scope = miniextendr_api::ProtectScope::new();
        let host = scope
            .protect(miniextendr_api::trait_abi::ccall::mx_wrap(
                __mx_wrap_RefArgHost(RefArgHost { base: 10 }),
            ))
            .get();
        let other = ExternalPtr::new(RefArgOther { value: 5 });
        let other_sexp = scope.protect_raw(other.as_sexp());
        let held = other.borrow();
        RefArgsView::from_sexp(host).bump(other_sexp, 1);
        held.value
    }
}
