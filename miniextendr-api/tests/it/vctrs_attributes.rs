//! Root vctrs attributes at production, including across ProtectScope spills.
#![cfg(feature = "vctrs")]

use crate::r_test_utils;

use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::list::NamedList;
use miniextendr_api::protect_headroom::with_protect_headroom;
use miniextendr_api::{
    IntoR, IntoVctrs, Preserved, ProtectScope, SEXP, SexpExt, Vctrs, VctrsClass, new_list_of,
    new_rcrd, new_vctr,
};

/// The tests share one R session. Restore normal collection even on a failed assertion.
fn with_gctorture<T>(f: impl FnOnce() -> T) -> T {
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            unsafe { r_eval_str_global("gctorture(FALSE)").unwrap() };
        }
    }

    unsafe { r_eval_str_global("gctorture(TRUE)").unwrap() };
    let _restore = Restore;
    f()
}

/// Build fresh attributes, then allocate each constructor's payload. Check
/// every value after dropping the producing scope: the objects now own them.
fn check_constructors(names: &[String]) {
    unsafe {
        let (vctr, rcrd, list) = {
            let inputs = ProtectScope::new();
            let attrs: Vec<_> = names
                .iter()
                .map(|name| (name.as_str(), inputs.scalar_string(name)))
                .collect();

            let vctr =
                Preserved::new(new_vctr(vec![3.5].into_sexp(), &["length"], &attrs, None).unwrap());
            let col = inputs.scalar_integer(17);
            let fields: NamedList = [("n", col.get())].into_iter().collect();
            let rcrd = Preserved::new(new_rcrd(fields.as_list(), &["record"], &attrs).unwrap());
            let ptype = inputs.protect(Vec::<i32>::new().into_sexp());
            let list = Preserved::new(
                new_list_of(
                    NamedList::default().as_list(),
                    Some(ptype.get()),
                    Some(0),
                    &["integers"],
                    &attrs,
                )
                .unwrap(),
            );
            (vctr, rcrd, list)
        };

        assert_eq!(vctr.as_real(), Some(3.5));
        assert_eq!(rcrd.vector_elt(0).as_integer(), Some(17));
        assert!(list.get_attr(SEXP::symbol("ptype")).is_integer());
        assert_eq!(list.get_attr(SEXP::symbol("size")).as_integer(), Some(0));
        for name in names {
            let key = SEXP::symbol(name);
            for obj in [&vctr, &rcrd, &list] {
                assert_eq!(obj.get_attr(key).string_elt_str(0), Some(name.as_str()));
            }
        }
    }
}

#[test]
fn fresh_attributes_survive_spill_under_gctorture() {
    r_test_utils::with_r_thread(|| {
        let names = (0..70).map(|i| format!("gc_attr_{i}")).collect::<Vec<_>>();
        with_gctorture(|| check_constructors(&names));
    });
}

#[test]
fn many_attributes_fit_limited_protect_stack_headroom() {
    r_test_utils::with_r_thread(|| {
        let names = (0..5_000)
            .map(|i| format!("large_attr_{i}"))
            .collect::<Vec<_>>();
        with_protect_headroom(1_000, || check_constructors(&names));
    });
}

#[derive(Vctrs)]
#[vctrs(class = "attribute_test_list", base = "list", ptype = "integer()")]
struct IntList {
    #[vctrs(data)]
    values: Vec<Vec<i32>>,
}

/// Build the list under gctorture, and check what vctrs reads from it: the
/// prototype of the elements, and no `size`, since they may differ in size.
#[test]
fn list_derive_sets_the_prototype_and_no_size() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let make = || IntList {
            values: vec![vec![3, 5], vec![7]],
        };
        assert!(make().attrs(&scope).is_empty());
        let output = with_gctorture(|| scope.protect(make().into_vctrs().unwrap()));
        let ptype = output.get_attr(SEXP::symbol("ptype"));
        assert!(ptype.is_integer());
        assert_eq!(ptype.xlength(), 0);
        assert_eq!(output.get_attr(SEXP::symbol("size")), SEXP::nil());
        assert_eq!(output.vector_elt(0).as_slice::<i32>(), &[3, 5]);
        assert_eq!(output.vector_elt(1).as_slice::<i32>(), &[7]);

        // The expression is evaluated once per type.
        let again = with_gctorture(|| scope.protect(make().into_vctrs().unwrap()));
        assert_eq!(again.get_attr(SEXP::symbol("ptype")), ptype);
    });
}

#[derive(Vctrs)]
#[vctrs(class = "bad_prototype", base = "list", ptype = "no_such_function()")]
struct BadPrototype {
    #[vctrs(data)]
    values: Vec<Vec<i32>>,
}

#[test]
fn a_prototype_r_refuses_is_an_error_that_names_it() {
    r_test_utils::with_r_thread(|| {
        let error = BadPrototype { values: vec![] }.into_vctrs().unwrap_err();
        let message = error.to_string();
        assert!(message.contains("`no_such_function()`"), "{message}");
        assert!(message.contains("could not find function"), "{message}");
    });
}

#[derive(Vctrs)]
#[vctrs(
    class = "measurement",
    base = "record",
    extends = "point",
    extends = "sample"
)]
struct Measurement {
    #[vctrs(data)]
    value: Vec<f64>,
    r#type: Vec<i32>,
    #[vctrs(skip)]
    _cache: (),
}

#[test]
fn record_derive_keeps_parent_order_and_private_field_names() {
    use miniextendr_api::TryFromSexp;

    r_test_utils::with_r_thread(|| {
        let make = || {
            Preserved::new(
                Measurement {
                    value: vec![1.0, 3.0],
                    r#type: vec![2, 4],
                    _cache: (),
                }
                .into_vctrs()
                .unwrap(),
            )
        };
        let first = with_gctorture(make);
        first.get_names().set_string_elt(0, SEXP::charsxp("edited"));
        let next = with_gctorture(make);
        assert_eq!(
            Vec::<String>::try_from_sexp(next.get_names()).unwrap(),
            ["value", "type"]
        );
        assert_eq!(
            Vec::<String>::try_from_sexp(next.get_class()).unwrap(),
            ["measurement", "point", "sample", "vctrs_rcrd", "vctrs_vctr"]
        );
        assert_eq!(Measurement::additional_classes(), ["point", "sample"]);
    });
}

// region: The type form and the attribute form

/// Each element type's R vector is the one `VctrsElement` promises, with and
/// without `Option`, and a vector of its vectors is a list.
#[test]
fn every_element_type_becomes_the_vector_it_names() {
    use std::borrow::Cow;
    use std::ffi::OsString;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::Arc;

    use miniextendr_api::{RLogical, Rboolean, Rcomplex, VctrsPayload};

    fn check<T: VctrsPayload + IntoR>(value: T) {
        let output = Preserved::new(value.into_sexp());
        let name = std::any::type_name::<T>();
        assert_eq!(output.type_of(), T::BASE.sexptype(), "{name}");
    }
    macro_rules! elements {
        ($($value:expr),+ $(,)?) => {$(
            check(vec![$value]);
            check(vec![Some($value), None]);
        )+};
    }

    r_test_utils::with_r_thread(|| {
        elements![
            true,
            RLogical::TRUE,
            Rboolean::TRUE,
            1i32,
            1i16,
            1i8,
            1u16,
            1.5f64,
            1.5f32,
            String::from("a"),
            "a",
            Cow::Borrowed("a"),
            Box::<str>::from("a"),
            Rc::<str>::from("a"),
            Arc::<str>::from("a"),
            PathBuf::from("a"),
            OsString::from("a"),
        ];
        #[cfg(feature = "num-complex")]
        elements![num_complex::Complex::new(1.0, 2.0)];
        check(vec![1u8]);
        check(vec![Rcomplex { r: 1.0, i: 2.0 }]);

        check(std::collections::VecDeque::from([1i32]));
        check(vec![1i32].into_boxed_slice());
        check([1i32, 2]);
        check([1i32].as_slice());
        check(Cow::Borrowed([1i32].as_slice()));
        check(vec![vec![1i32]]);
        check(vec![Some(vec![1i32]), None]);
        check(vec![vec![vec![1i32]]]);
    });
}

/// Classes in pairs: the type decides in the first, the attribute says the same
/// in the second. The names have the same length, so their R text lines up.
mod pairs {
    #![allow(dead_code)]
    // A vctrs constructor returns the vector.
    #![allow(clippy::new_ret_no_self)]

    use miniextendr_api::{IntoList, PreferList, Rcomplex, Vctrs, miniextendr};

    macro_rules! derived {
        ($($typed:ident $typed_class:literal, $written:ident $written_class:literal:
            $field:ty, [$($options:tt)*], [$($both:tt)*];)+) => {$(
            #[derive(Vctrs)]
            #[vctrs(class = $typed_class, $($both)*)]
            pub struct $typed {
                #[vctrs(data)]
                pub values: $field,
            }
            #[derive(Vctrs)]
            #[vctrs(class = $written_class, $($options)*, $($both)*)]
            pub struct $written {
                #[vctrs(data)]
                pub values: $field,
            }
        )+};
    }
    derived! {
        TypedLgl "typed_lgl", WroteLgl "wrote_lgl": Vec<Option<bool>>, [base = "logical"], [];
        TypedInt "typed_int", WroteInt "wrote_int": Vec<i32>, [base = "integer"],
            [abbr = "n", arith, math, coerce = "integer", extends = "number", proxy_equal];
        TypedDbl "typed_dbl", WroteDbl "wrote_dbl": Vec<f64>, [base = "double"],
            [inherit_base = true, coerce = "double"];
        TypedCpl "typed_cpl", WroteCpl "wrote_cpl": Vec<Rcomplex>, [base = "complex"], [arith];
        TypedChr "typed_chr", WroteChr "wrote_chr": Vec<String>, [base = "character"],
            [arith, math, coerce = "character", proxy_order];
        TypedRaw "typed_raw", WroteRaw "wrote_raw": Vec<u8>, [base = "raw"], [];
        TypedLst "typed_lst", WroteLst "wrote_lst": Vec<Vec<i32>>,
            [base = "list", ptype = "integer()"], [proxy_equal, proxy_compare, proxy_order];
        TypedNst "typed_nst", WroteNst "wrote_nst": Vec<Vec<Vec<i32>>>,
            [base = "list", ptype = "list()"], [];
        TypedPty "typed_pty", WrotePty "wrote_pty": Vec<Vec<f64>>, [base = "list"],
            [ptype = "vctrs::new_date()"];
    }

    #[derive(Vctrs)]
    #[vctrs(class = "typed_rcd", proxy_compare)]
    pub struct TypedRcd {
        #[vctrs(data)]
        pub x: Vec<f64>,
        pub y: Vec<String>,
        #[vctrs(skip)]
        pub cache: Option<String>,
    }
    #[derive(Vctrs)]
    #[vctrs(class = "wrote_rcd", base = "record", proxy_compare)]
    pub struct WroteRcd {
        #[vctrs(data)]
        pub x: Vec<f64>,
        pub y: Vec<String>,
        #[vctrs(skip)]
        pub cache: Option<String>,
    }

    #[derive(IntoList, PreferList)]
    pub struct Fraction {
        n: Vec<i32>,
        d: Vec<i32>,
    }

    macro_rules! blocks {
        ($($typed:ident, $written:ident: $payload:ty, [$($options:tt)*], [$($both:tt)*];)+) => {$(
            pub struct $typed;
            #[miniextendr(vctrs($($both)*), internal)]
            impl $typed {
                /// A vector.
                pub fn new() -> $payload {
                    unimplemented!()
                }
            }
            pub struct $written;
            #[miniextendr(vctrs($($options)*, $($both)*), internal)]
            impl $written {
                /// A vector.
                pub fn new() -> $payload {
                    unimplemented!()
                }
            }
        )+};
    }
    blocks! {
        TypedInteger, WroteInteger: Vec<i32>, [kind = "vctr", base = "integer"], [abbr = "n"];
        TypedDouble, WroteDouble: Result<Vec<f64>, String>, [kind = "vctr", base = "double"],
            [inherit_base_type = true];
        TypedLists, WroteLists: Vec<Vec<String>>, [kind = "list_of", ptype = "character()"], [];
        TypedFields, WroteFields: Fraction, [kind = "rcrd"], [];
        TypedPlain, WrotePlain: Vec<Vec<i32>>, [base = "list"], [kind = "vctr"];
    }
}

/// The derive's R code is the same text whether the field or the attribute says
/// the base, and so is the metadata on the Rust side.
#[test]
fn both_forms_of_the_derive_generate_the_same_r_code() {
    use miniextendr_api::registry::MX_R_WRAPPERS;

    fn r_code(class: &str) -> String {
        let definition = format!("format.{class} <- ");
        let entries: Vec<_> = MX_R_WRAPPERS
            .iter()
            .filter(|entry| entry.content.contains(&definition))
            .collect();
        assert_eq!(entries.len(), 1, "{class}");
        // The first line names the Rust type and its position.
        let (header, code) = entries[0].content.split_once('\n').unwrap();
        assert!(header.starts_with("# Generated from Rust derive(Vctrs) on `"));
        code.replace(class, "CLASS")
    }
    fn metadata<T: VctrsClass>() -> String {
        format!(
            "{:?}",
            (
                T::KIND,
                T::BASE_TYPE,
                T::INHERIT_BASE_TYPE,
                T::PTYPE,
                T::SIZE,
                T::ABBR,
                T::additional_classes(),
            )
        )
    }
    macro_rules! same {
        ($($typed:ident, $written:ident;)+) => {$(
            let (typed, written) = (pairs::$typed::CLASS_NAME, pairs::$written::CLASS_NAME);
            assert_eq!(r_code(typed), r_code(written));
            assert_eq!(metadata::<pairs::$typed>(), metadata::<pairs::$written>());
        )+};
    }
    same! {
        TypedLgl, WroteLgl; TypedInt, WroteInt; TypedDbl, WroteDbl; TypedCpl, WroteCpl;
        TypedChr, WroteChr; TypedRaw, WroteRaw; TypedLst, WroteLst; TypedNst, WroteNst;
        TypedPty, WrotePty; TypedRcd, WroteRcd;
    }
    assert!(r_code("typed_int").contains("vctrs::new_vctr(integer(0), class ="));
    assert!(r_code("typed_lst").contains("ptype = integer()"));
}

/// The impl block's class definition and settings are the same text too.
#[test]
fn both_forms_of_the_impl_block_generate_the_same_r_code() {
    use miniextendr_api::registry::MX_CLASS_BLOCKS;

    fn block(rust_type: &str) -> [String; 4] {
        let entry = MX_CLASS_BLOCKS
            .iter()
            .find(|entry| entry.class.rust_type == rust_type)
            .unwrap_or_else(|| panic!("no block for {rust_type}"));
        [entry.settings, entry.head, entry.members, entry.class_docs].map(|part| {
            // Source comments give the line of the method.
            part.lines()
                .filter(|line| !line.starts_with("# "))
                .collect::<Vec<_>>()
                .join("\n")
                .replace(rust_type, "Class")
                .replace(&rust_type.to_lowercase(), "class")
        })
    }
    for (typed, written) in [
        ("TypedInteger", "WroteInteger"),
        ("TypedDouble", "WroteDouble"),
        ("TypedLists", "WroteLists"),
        ("TypedFields", "WroteFields"),
        ("TypedPlain", "WrotePlain"),
    ] {
        assert_eq!(block(typed), block(written));
    }
    let [settings, head, ..] = block("TypedInteger");
    assert_eq!(
        settings,
        r#"vctrs(kind = "vctr", base = "integer", abbr = "n"), internal"#
    );
    assert!(
        head.contains("vctrs::new_vctr(integer(), class ="),
        "{head}"
    );
    let [settings, head, ..] = block("TypedLists");
    assert_eq!(
        settings,
        r#"vctrs(kind = "list_of", ptype = "character()"), internal"#
    );
    assert!(head.contains("ptype = character()"), "{head}");
}
// endregion
