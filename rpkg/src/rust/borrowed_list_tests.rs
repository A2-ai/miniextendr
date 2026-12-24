//! Lists of objects a function borrows for the call (#2104): `Vec<&T>`,
//! `Vec<&mut T>`, `Vec` of the views, and an `Option` of one of these.

use miniextendr_api::expression::RCall;
use miniextendr_api::{
    ExternalPtr, ExternalPtrMut, ExternalPtrRef, List, OwnedProtect, SEXP, SliceView, miniextendr,
};

// region: Classes

/// An env-class element.
#[derive(ExternalPtr)]
pub struct ListedEnv {
    value: i32,
    name: String,
}

#[miniextendr(env, noexport)]
impl ListedEnv {
    /// @param value Integer scalar.
    /// @param name String.
    pub fn new(value: i32, name: String) -> Self {
        Self { value, name }
    }

    pub fn value(&self) -> i32 {
        self.value
    }

    /// Adds the values of `others` to this one's.
    /// @param others A list of `ListedEnv`s.
    pub fn absorb(&mut self, others: Vec<&Self>) -> i32 {
        self.value += others.iter().map(|other| other.value).sum::<i32>();
        self.value
    }
}

/// An R6 element.
#[derive(ExternalPtr)]
pub struct ListedR6 {
    values: Vec<i32>,
}

#[miniextendr(r6, noexport)]
impl ListedR6 {
    /// @param values Integer vector.
    pub fn new(values: Vec<i32>) -> Self {
        Self { values }
    }

    /// A lazy snapshot of the values.
    pub fn snapshot(self: ExternalPtr<Self>) -> SliceView<Self, i32> {
        self.slice_view(|item| &item.values)
    }
}

/// An S3 element.
#[derive(ExternalPtr)]
pub struct ListedS3 {
    value: i32,
}

#[miniextendr(s3, internal)]
impl ListedS3 {
    /// @param value Integer scalar.
    pub fn new(value: i32) -> Self {
        Self { value }
    }
}

// endregion

// region: Functions over lists

/// Calls the R function `f` with no arguments; an R error unwinds.
fn call_back(f: SEXP) {
    unsafe {
        RCall::from_sexp(f).eval_with_handlers(miniextendr_api::sys::R_GlobalEnv);
    }
}

/// Calls `f()` while holding `items` shared, then returns their sum.
/// @param items A list of `ListedEnv`s.
/// @param f An R function of no arguments.
#[miniextendr(noexport)]
pub fn borrowed_list_sum(items: Vec<&ListedEnv>, f: SEXP) -> i32 {
    call_back(f);
    items.iter().map(|item| item.value).sum()
}

/// Calls `f()` while holding `items` exclusively, then adds 1 to each.
/// @param items A list of `ListedEnv`s.
/// @param f An R function of no arguments.
#[miniextendr(noexport)]
pub fn borrowed_list_bump(items: Vec<&mut ListedEnv>, f: SEXP) -> i32 {
    call_back(f);
    items
        .into_iter()
        .map(|item| {
            item.value += 1;
            item.value
        })
        .sum()
}

/// The names, borrowed from the elements until the result is converted.
/// @param items A list of `ListedEnv`s.
#[miniextendr(noexport)]
pub fn borrowed_list_names(items: Vec<&ListedEnv>) -> Vec<&str> {
    items.into_iter().map(|item| item.name.as_str()).collect()
}

/// The elements' external pointers, through shared views.
/// @param items A list of `ListedEnv`s.
#[miniextendr(noexport)]
pub fn borrowed_list_objects(items: Vec<ExternalPtrRef<'_, ListedEnv>>) -> List {
    let objects = items.iter().map(ExternalPtrRef::as_sexp).collect();
    // SAFETY: on R's main thread, and the handle behind each view roots its
    // object for the call.
    unsafe { List::from_raw_values(objects) }
}

/// Doubles each element through exclusive views.
/// @param items A list of `ListedEnv`s.
#[miniextendr(noexport)]
pub fn borrowed_list_double(items: Vec<ExternalPtrMut<'_, ListedEnv>>) {
    for mut item in items {
        item.value *= 2;
    }
}

/// Adds the values of `items` to `target`.
/// @param target A `ListedEnv`.
/// @param items A list of `ListedEnv`s.
#[miniextendr(noexport)]
pub fn borrowed_list_into(target: &mut ListedEnv, items: Vec<&ListedEnv>) -> i32 {
    target.value += items.iter().map(|item| item.value).sum::<i32>();
    target.value
}

/// The number of elements, `-1` for `NULL`; adds 1 to each.
/// @param items A list of `ListedEnv`s or `NULL`.
#[miniextendr(noexport)]
pub fn borrowed_list_optional(items: Option<Vec<&mut ListedEnv>>) -> i32 {
    items.map_or(-1, |items| {
        let n = items.len();
        for item in items {
            item.value += 1;
        }
        i32::try_from(n).unwrap()
    })
}

/// Adds 1 to every value of every element.
/// @param items A list of `ListedR6`s.
#[miniextendr(noexport)]
pub fn borrowed_list_bump_r6(items: Vec<&mut ListedR6>) -> i32 {
    items
        .into_iter()
        .map(|item| {
            item.values.iter_mut().for_each(|value| *value += 1);
            item.values.iter().sum::<i32>()
        })
        .sum()
}

/// The sum of a list of S3 objects.
/// @param items A list of `ListedS3`s.
#[miniextendr(noexport)]
pub fn borrowed_list_sum_s3(items: Vec<&ListedS3>) -> i32 {
    items.iter().map(|item| item.value).sum()
}

/// Moves the value out of `item`, which leaves its object without one.
/// @param item A `ListedEnv`.
#[miniextendr(noexport)]
pub fn borrowed_list_release(item: ExternalPtr<ListedEnv>) -> i32 {
    ExternalPtr::into_inner(item).value
}

// endregion

/// Run the generated wrapper of [`borrowed_list_bump`] on class-wrapped
/// elements whose pointers lose their only R reference during the call. Each
/// handle's own root has to keep its value alive under the borrow.
///
/// No arguments: picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_borrowed_object_list() {
    use miniextendr_api::expression::r_eval_str_global;
    use miniextendr_api::{IntoR, TryFromSexp};

    unsafe {
        let make = OwnedProtect::new(
            r_eval_str_global(
                "function(ptrs) lapply(ptrs, function(p) list2env(list(.ptr = p), parent = emptyenv()))",
            )
            .unwrap(),
        );
        let clear = OwnedProtect::new(
            r_eval_str_global(
                "function(items) function() { for (e in items) assign('.ptr', NULL, envir = e); gc(); NULL }",
            )
            .unwrap(),
        );
        let global = miniextendr_api::sys::R_GlobalEnv;
        let ptrs: Vec<ExternalPtr<ListedEnv>> = (0..8)
            .map(|value| {
                ExternalPtr::new(ListedEnv {
                    value,
                    name: format!("item-{value}"),
                })
            })
            .collect();
        let items = OwnedProtect::new(
            RCall::from_sexp(make.get())
                .arg_value(ptrs)
                .eval(global)
                .unwrap(),
        );
        let f = OwnedProtect::new(
            RCall::from_sexp(clear.get())
                .arg_value(items.get())
                .eval(global)
                .unwrap(),
        );
        let sum = OwnedProtect::new(C_miniextendr_borrowed_list_bump(
            SEXP::nil().into_sexp(),
            items.get(),
            f.get(),
        ));
        assert_eq!(i32::try_from_sexp(sum.get()).unwrap(), 36);
    }
}
