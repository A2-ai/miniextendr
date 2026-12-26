//! Which standalone wrappers pass their frame (`miniextendr_api::frame`), and
//! what each side of one looks like.

use super::{normalize_tokens, r_wrapper_text};
use quote::quote;

/// The R wrapper text and the whitespace-free expansion of the function `item`.
fn expansion(attr: proc_macro2::TokenStream, item: proc_macro2::TokenStream) -> (String, String) {
    let expanded: proc_macro2::TokenStream = crate::expand_fn(attr, item);
    let wrapper =
        r_wrapper_text(expanded.clone()).unwrap_or_else(|| panic!("no R wrapper in\n{expanded}"));
    (wrapper.trim_end().to_string(), normalize_tokens(expanded))
}

/// A wrapper whose arguments are all plain formals passes its frame alone,
/// to the function's frame entry, and checks nothing after the `.Call()`.
/// The frame entry forces each formal by its R name and calls the C wrapper,
/// which keeps its signature and its registration.
#[test]
fn plain_wrapper_passes_its_frame() {
    let (wrapper, tokens) = expansion(
        quote!(),
        quote! {
            pub fn scale(#[miniextendr(r_name = "conf.level")] level: f64, r#type: i32) -> f64 {
                unimplemented!()
            }
        },
    );
    assert!(
        wrapper.ends_with("\n  .Call(C_miniextendr_macros__mx_frame_scale, environment())\n}"),
        "{wrapper}"
    );
    for gone in ["sys.call()", ".val", "rust_condition_value"] {
        assert!(!wrapper.contains(gone), "`{gone}` in\n{wrapper}");
    }
    for needle in [
        // The frame entry and its registration.
        "unsafeextern\"C-unwind\"fnC_miniextendr_macros__mx_frame_scale(__mx_frame:::miniextendr_api::SEXP",
        "::miniextendr_api::frame::Formal::checked(c\"conf.level\",",
        "::miniextendr_api::frame::Formal::checked(c\"type\",",
        "::miniextendr_api::frame::__mx_call(__mx_frame,&FORMALS,|[value_0,value_1]|\
         C_miniextendr_macros_scale(__mx_frame,value_0,value_1)",
        "name:c\"C_miniextendr_macros__mx_frame_scale\".as_ptr()",
        "numArgs:1,",
        // The C wrapper, as every function has it.
        "fnC_miniextendr_macros_scale(__miniextendr_call:::miniextendr_api::SEXP,",
        "::miniextendr_api::deferred_condition::finish(",
        "name:c\"C_miniextendr_macros_scale\".as_ptr()",
        "numArgs:3,",
    ] {
        assert!(tokens.contains(needle), "no `{needle}` in\n{tokens}");
    }
    // Signature order: R forces the formals in the order the function lists them.
    assert!(
        tokens.find("Formal::checked(c\"conf.level\"") < tokens.find("Formal::checked(c\"type\""),
        "{tokens}"
    );
}

/// A function without arguments passes its frame too: the frame is the call
/// its conditions report.
#[test]
fn no_argument_wrapper_passes_its_frame() {
    let (wrapper, tokens) = expansion(
        quote!(),
        quote! { pub fn now() -> f64 { unimplemented!() } },
    );
    assert!(
        wrapper.ends_with("{\n  .Call(C_miniextendr_macros__mx_frame_now, environment())\n}"),
        "{wrapper}"
    );
    assert!(
        tokens.contains("__mx_call(__mx_frame,&FORMALS,|[]|C_miniextendr_macros_now(__mx_frame)"),
        "{tokens}"
    );
}

/// What follows the `.Call()` (an invisible return, a class wrap, the seed
/// attribute) reads `.val`, with no condition check in between.
#[test]
fn frame_wrapper_keeps_its_return_expression() {
    let (wrapper, _) = expansion(
        quote!(),
        quote! { pub fn touch(x: i32) { unimplemented!() } },
    );
    assert!(
        wrapper.ends_with(
            "\n  .val <- .Call(C_miniextendr_macros__mx_frame_touch, environment())\n  invisible(.val)\n}"
        ),
        "{wrapper}"
    );
}

/// An S3 method already reports its frame as the call, so one with plain
/// formals passes it alone as well.
#[test]
fn s3_method_with_plain_formals_passes_its_frame() {
    let (wrapper, tokens) = expansion(
        quote!(s3(generic = "length", class = "mx_len")),
        quote! { pub fn length_mx_len(x: i32) -> i32 { unimplemented!() } },
    );
    assert!(
        wrapper
            .ends_with("\n  .Call(C_miniextendr_macros__mx_frame_length_mx_len, environment())\n}"),
        "{wrapper}"
    );
    assert!(tokens.contains("frame::__mx_call("), "{tokens}");
}

/// A wrapper that computes one of its arguments in R, or that reports another
/// call than its own, keeps passing its arguments and the call.
#[test]
fn other_wrappers_keep_passing_arguments() {
    for (attr, item, call_arg) in [
        (
            quote!(),
            quote! { pub fn f(x: i32, _dots: &Dots) -> i32 { unimplemented!() } },
            ".call = sys.call(), x, list(...))",
        ),
        (
            quote!(),
            quote! { pub fn f(x: i32, rest: LazyDots) -> i32 { unimplemented!() } },
            ".call = sys.call(), x, environment())",
        ),
        (
            quote!(),
            quote! { pub fn f(x: i32, n: NArgs) -> i32 { unimplemented!() } },
            ".call = sys.call(), x, nargs())",
        ),
        (
            quote!(),
            quote! { pub fn f(x: Missing<i32>) -> i32 { unimplemented!() } },
            ".call = sys.call(), if (missing(x)) quote(expr=) else x)",
        ),
        (
            quote!(),
            quote! { pub fn f(x: Quoted) -> i32 { unimplemented!() } },
            ".call = sys.call(), ",
        ),
        (
            quote!(),
            quote! { pub fn f(x: i32, call: Call) -> i32 { unimplemented!() } },
            ".call = sys.call(), x)",
        ),
        (
            quote!(call = none),
            quote! { pub fn f(x: i32) -> i32 { unimplemented!() } },
            ".call = FALSE, x)",
        ),
        (
            quote!(call_arg),
            quote! { pub fn f(x: i32) -> i32 { unimplemented!() } },
            ".call = .mx_call, x)",
        ),
        (
            quote!(call = caller, noexport),
            quote! { pub fn f(x: i32) -> i32 { unimplemented!() } },
            ".call = .mx_call, x)",
        ),
    ] {
        let (wrapper, tokens) = expansion(attr, item);
        assert!(
            wrapper.contains(&format!(".Call(C_miniextendr_macros_f, {call_arg}")),
            "no `{call_arg}` in\n{wrapper}"
        );
        assert!(wrapper.contains("rust_condition_value"), "{wrapper}");
        assert!(!tokens.contains("miniextendr_api::frame::"), "{tokens}");
    }
}

/// A function with `c_symbol` names its routine to call it, so the wrapper
/// keeps calling that routine with the arguments.
#[test]
fn named_routine_keeps_passing_arguments() {
    let (wrapper, tokens) = expansion(
        quote!(c_symbol = "C_custom_f"),
        quote! { pub fn f(x: i32) -> i32 { unimplemented!() } },
    );
    assert!(
        wrapper.contains(".Call(C_custom_f, .call = sys.call(), x)"),
        "{wrapper}"
    );
    assert!(!tokens.contains("miniextendr_api::frame::"), "{tokens}");
}

/// A function named like the frame entries is escaped, as every `_mx_` name
/// is, so its C wrapper is never another function's frame entry.
#[test]
fn frame_entry_name_is_reserved() {
    let (_, tokens) = expansion(
        quote!(),
        quote! { pub fn _mx_frame_f(x: i32) -> i32 { unimplemented!() } },
    );
    assert!(
        !tokens.contains("fnC_miniextendr_macros__mx_frame_f("),
        "{tokens}"
    );
}

// region: the type checks that move to the frame entry

/// The `ArgCheck` the frame entry of `pub fn f(x: <ty>)` holds, as
/// `<storage>[ scalar][ <absent>]`, after checking that the wrapper has no
/// guard and that the C wrapper's conversion of `x` has the same prefix.
fn moved_check(attr: proc_macro2::TokenStream, ty: proc_macro2::TokenStream) -> String {
    let (wrapper, tokens) = expansion(attr, quote! { pub fn f(x: #ty) { unimplemented!() } });
    assert!(!wrapper.contains("miniextendr_arg_error"), "{wrapper}");
    let field = |name: &str| {
        let start = tokens
            .find(&format!("{name}:"))
            .unwrap_or_else(|| panic!("no `{name}` in\n{tokens}"));
        let rest = &tokens[start + name.len() + 1..];
        rest.split([',', '}'])
            .next()
            .unwrap_or_default()
            .rsplit("::")
            .next()
            .unwrap_or_default()
            .to_string()
    };
    // The prefix can hold a comma: read it as a literal.
    let prefix = tokens
        .split("prefix:")
        .nth(1)
        .and_then(|rest| rest.split("\",rust_type:").next())
        .unwrap_or_else(|| panic!("no prefix in\n{tokens}"));
    assert_eq!(
        tokens.matches(&format!("{prefix}\"")).count(),
        2,
        "`{prefix}` is not the conversion's prefix in\n{tokens}"
    );
    let mut check = field("storage");
    if field("scalar") == "true" {
        check.push_str(" scalar");
    }
    match field("absent").as_str() {
        "Never" => {}
        absent => {
            check.push(' ');
            check.push_str(absent);
        }
    }
    check
}

/// Every type with a type check has it in the frame entry, by the storage and
/// the length its conversion reads, and in the conversion's words. The options
/// are spelled, so that the feature defaults of this build don't matter.
#[test]
fn type_checks_run_in_the_frame_entry() {
    let plain = || quote!(no_strict, no_coerce);
    for (ty, expected) in [
        (quote!(i32), "Integer scalar"),
        (quote!(&i32), "Integer scalar"),
        (quote!(f64), "Double scalar"),
        (quote!(bool), "Logical scalar"),
        (quote!(&str), "Character scalar"),
        (quote!(PathBuf), "Character scalar"),
        (quote!(u8), "Raw scalar"),
        (quote!(Rcomplex), "Complex scalar"),
        (quote!(f32), "Numeric scalar"),
        (quote!(i64), "Numeric scalar"),
        (quote!(u32), "Numeric scalar"),
        (quote!(AsNumeric), "NumberOrText scalar"),
        (quote!(AsInteger), "NumberOrText scalar"),
        (quote!(AsCharacter), "Atomic scalar"),
        (quote!(Vec<i32>), "Integer"),
        (quote!(&[i32]), "Integer"),
        (quote!(Vec<f64>), "Double"),
        (quote!(Vec<f32>), "Numeric"),
        (quote!(Vec<bool>), "Logical"),
        (quote!(Vec<Option<String>>), "Character"),
        (quote!(Vec<i64>), "Whole"),
        (quote!(Vec<u16>), "Whole"),
        (quote!(AsNumericVec), "NumberOrText"),
        (quote!(AsCharacterVec), "Atomic"),
        (quote!(List), "List"),
        (quote!(HashMap<String, i32>), "List"),
        (quote!(RFunction), "Function"),
        (quote!(Option<i32>), "Integer scalar NullOrPlainNa"),
        (quote!(Nullable<bool>), "Logical scalar NullOrPlainNa"),
        (quote!(Option<Vec<i32>>), "Integer Null"),
        (quote!(Option<List>), "List Null"),
        (quote!(Option<RFunction>), "Function Null"),
        (quote!(Strict<i64>), "StrictNumeric scalar"),
        (quote!(Strict<Vec<u64>>), "StrictWhole"),
        (quote!(Vec<Strict<i64>>), "IntegerOrDouble"),
        (quote!(Lax<i32>), "Whole scalar"),
    ] {
        assert_eq!(moved_check(plain(), ty.clone()), expected, "{ty}");
    }
    for (ty, expected) in [
        (quote!(i32), "Whole scalar"),
        (quote!(f64), "Numeric scalar"),
        (quote!(bool), "LogicalOrInteger scalar"),
        (quote!(Vec<i32>), "Whole"),
        (quote!(Vec<f64>), "Numeric"),
        (quote!(Vec<bool>), "LogicalOrInteger"),
        // A lazy vector is tested by storage alone.
        (quote!(RVector<i32>), "AnyNumeric"),
        (quote!(RVector<Option<f64>>), "AnyNumeric"),
        (quote!(RVector<bool>), "LogicalOrInteger"),
        (quote!(Option<i32>), "Whole scalar NullOrPlainNa"),
    ] {
        let check = moved_check(quote!(no_strict, coerce), ty.clone());
        assert_eq!(check, expected, "coerced {ty}");
    }
    for (ty, expected) in [
        (quote!(u64), "StrictNumeric scalar"),
        (quote!(Vec<i64>), "StrictWhole"),
        // Not a type the strict setting covers.
        (quote!(i32), "Integer scalar"),
    ] {
        let check = moved_check(quote!(strict, no_coerce), ty.clone());
        assert_eq!(check, expected, "strict {ty}");
    }
}

/// A type the check table does not know has no check in the frame entry
/// either: its conversion decides.
#[test]
fn opaque_types_are_forced_unchecked() {
    let (_, tokens) = expansion(
        quote!(),
        quote! { pub fn f(x: SEXP, y: Dose, z: Either<i32, String>) { unimplemented!() } },
    );
    assert_eq!(tokens.matches("frame::Formal::new(").count(), 3, "{tokens}");
    assert!(!tokens.contains("ArgCheck"), "{tokens}");
}

/// The formals (`x`, `y`, `z`) whose type is checked by the frame entry and by
/// an R guard.
fn checked_where(
    attr: proc_macro2::TokenStream,
    item: proc_macro2::TokenStream,
) -> (String, String) {
    let (wrapper, tokens) = expansion(attr, item);
    let entry = ["x", "y", "z"]
        .iter()
        .filter(|p| tokens.contains(&format!("frame::Formal::checked(c\"{p}\",")))
        .copied()
        .collect();
    let guards = ["x", "y", "z"]
        .iter()
        .filter(|p| {
            wrapper.lines().any(|line| {
                line.contains(&format!("miniextendr_arg_error(\"{p}\","))
                    && ["is.integer", "is.double", "is.list", "length("]
                        .iter()
                        .any(|test| line.contains(test))
            })
        })
        .copied()
        .collect();
    (entry, guards)
}

/// A type check moves only when nothing else in R runs after it: the entry
/// runs after the whole R body, so an R statement behind the check would
/// report first.
#[test]
fn only_the_last_type_checks_move() {
    let checks = |item| checked_where(quote!(preconditions, no_coerce, no_strict), item);
    let owned = |(a, b): (&str, &str)| (a.to_string(), b.to_string());
    for (item, expected) in [
        (quote! { pub fn f(x: i32, y: f64, z: List) {} }, ("xyz", "")),
        // `y`'s named check runs before `y`'s type check and after `x`'s.
        (
            quote! { pub fn f(x: i32, #[miniextendr(no_na)] y: f64, z: List) {} },
            ("yz", "x"),
        ),
        (
            quote! { pub fn f(x: i32, y: f64, #[miniextendr(not_inherits = "a")] z: List) {} },
            ("z", "xy"),
        ),
        (
            quote! { pub fn f(#[miniextendr(inherits = "a")] x: List, y: f64, z: i32) {} },
            ("xyz", ""),
        ),
        // The type check carries the author's message.
        (
            quote! {
                pub fn f(
                    x: i32,
                    #[miniextendr(inherits(class = "a", message = "an a"))] y: List,
                    z: i32,
                ) {}
            },
            ("z", "xy"),
        ),
        // A choice is matched after every guard.
        (
            quote! { pub fn f(x: i32, y: f64, #[miniextendr(choices("a", "b"))] z: &str) {} },
            ("", "xy"),
        ),
    ] {
        assert_eq!(checks(item.clone()), owned(expected), "{item}");
    }
    for (attr, expected) in [
        (
            quote!(preconditions, no_coerce, r_post_checks = "g(x)"),
            ("", "xy"),
        ),
        (
            quote!(preconditions, no_coerce, r_entry = "g(x)"),
            ("xy", ""),
        ),
        (
            quote!(preconditions, no_coerce, r_on_exit = "g()"),
            ("xy", ""),
        ),
        (quote!(preconditions, no_coerce, rng), ("xy", "")),
        // The switch drops what runs in R. The entry's checks stay.
        (quote!(no_preconditions, no_coerce), ("xy", "")),
        (
            quote!(no_preconditions, no_coerce, r_post_checks = "g(x)"),
            ("xy", ""),
        ),
        // No frame entry.
        (quote!(preconditions, no_coerce, call = none), ("", "xy")),
        (quote!(no_preconditions, no_coerce, call = none), ("", "")),
    ] {
        let item = quote! { pub fn f(x: i32, y: f64) {} };
        assert_eq!(checked_where(attr.clone(), item), owned(expected), "{attr}");
    }
}

/// `set.seed()` validates the seed: neither R nor the frame entry checks its
/// type, and the checks before the seed prelude stay in R.
#[test]
fn seed_parameter_has_no_check() {
    let (entry, guards) = checked_where(
        quote!(rng(seed = y), preconditions, no_coerce),
        quote! {
            pub fn f(x: i32, #[miniextendr(default = "NULL")] y: Option<i64>, rng: &RngGuard) -> f64 {
                unimplemented!()
            }
        },
    );
    assert_eq!((entry.as_str(), guards.as_str()), ("", "x"));
}

// endregion
