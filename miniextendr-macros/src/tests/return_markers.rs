//! A return marker and its attribute write the same R function.

use super::{fn_compile_errors, fn_r_wrapper};
use quote::quote;

/// Assert that the function `item` under the attribute `attr` has the same R
/// wrapper as each of `marked`, the function with the marker in its return
/// type instead.
fn assert_same_r(
    attr: proc_macro2::TokenStream,
    item: proc_macro2::TokenStream,
    marked: &[proc_macro2::TokenStream],
) {
    let expected = fn_r_wrapper(attr, item);
    for marked in marked {
        assert_eq!(fn_r_wrapper(quote!(), marked.clone()), expected, "{marked}");
    }
}

/// `Invisible<T>` / `Visible<T>` and `invisible` / `visible`, on a plain
/// function, around the return type and around the value of a container.
#[test]
fn visibility_markers_write_the_attribute() {
    assert_same_r(
        quote!(invisible),
        quote!(
            pub fn f(x: i32) -> i32 {
                x
            }
        ),
        &[quote!(
            pub fn f(x: i32) -> Invisible<i32> {
                Invisible(x)
            }
        )],
    );
    assert_same_r(
        quote!(visible),
        quote!(
            pub fn f(x: i32) {}
        ),
        &[quote!(
            pub fn f(x: i32) -> Visible<()> {
                Visible(())
            }
        )],
    );
    assert_same_r(
        quote!(invisible),
        quote!(
            pub fn f(x: i32) -> Result<i32, String> {
                Ok(x)
            }
        ),
        &[
            quote!(
                pub fn f(x: i32) -> Invisible<Result<i32, String>> {
                    Invisible(Ok(x))
                }
            ),
            quote!(
                pub fn f(x: i32) -> Result<Invisible<i32>, String> {
                    Ok(Invisible(x))
                }
            ),
        ],
    );
    assert_same_r(
        quote!(visible),
        quote!(
            pub fn f(x: i32) -> Result<(), String> {
                Ok(())
            }
        ),
        &[quote!(
            pub fn f(x: i32) -> Result<Visible<()>, String> {
                Ok(Visible(()))
            }
        )],
    );
    for container in [quote!(Option), quote!(Nullable)] {
        assert_same_r(
            quote!(invisible),
            quote!(pub fn f(x: i32) -> #container<i32> { None }),
            &[
                quote!(pub fn f(x: i32) -> Invisible<#container<i32>> { None }),
                quote!(pub fn f(x: i32) -> #container<Invisible<i32>> { None }),
            ],
        );
    }
}

/// A marker inside a container contradicts the attribute like one outside.
#[test]
fn visibility_marker_in_a_container_contradicts_the_attribute() {
    let errors = fn_compile_errors(
        quote!(visible),
        quote!(
            pub fn f() -> Result<Invisible<i32>, String> {
                Ok(Invisible(1))
            }
        ),
    );
    assert!(errors[0].contains("disagree"), "{errors:?}");
}

const STAGES: [(&str, &str); 4] = [
    ("experimental", "Experimental"),
    ("superseded", "Superseded"),
    ("soft-deprecated", "SoftDeprecated"),
    ("defunct", "Defunct"),
];

/// Each stage marker writes what `lifecycle = "..."` does, alone, next to a
/// visibility marker in either order, and inside a container.
#[test]
fn lifecycle_markers_write_the_attribute() {
    for (stage, marker) in STAGES {
        let marker = quote::format_ident!("{marker}");
        assert_same_r(
            quote!(lifecycle = #stage),
            quote!(
                pub fn f(x: i32) -> i32 {
                    x
                }
            ),
            &[
                quote!(pub fn f(x: i32) -> #marker<i32> { #marker(x) }),
                quote!(pub fn f(x: i32) -> miniextendr_api::#marker<i32> { #marker(x) }),
            ],
        );
        assert_same_r(
            quote!(lifecycle = #stage, invisible),
            quote!(
                pub fn f(x: i32) -> Result<i32, String> {
                    Ok(x)
                }
            ),
            &[
                quote!(pub fn f(x: i32) -> Invisible<#marker<Result<i32, String>>> { todo!() }),
                quote!(pub fn f(x: i32) -> #marker<Result<Invisible<i32>, String>> { todo!() }),
                quote!(pub fn f(x: i32) -> Result<#marker<Invisible<i32>>, String> { todo!() }),
            ],
        );
        // The marker is the `stage` of an option that gives only details.
        let expected = fn_r_wrapper(
            quote!(lifecycle(stage = #stage, when = "0.4.0", with = "g()")),
            quote!(
                pub fn f(x: i32) {}
            ),
        );
        for option in [
            quote!(lifecycle(when = "0.4.0", with = "g()")),
            quote!(lifecycle(stage = #stage, when = "0.4.0", with = "g()")),
        ] {
            assert_eq!(
                fn_r_wrapper(option, quote!(pub fn f(x: i32) -> #marker<()> { todo!() })),
                expected
            );
        }
    }
}

/// `#[deprecated]` gives a deprecation marker its version and note, as it does
/// the attribute.
#[test]
fn deprecation_markers_take_the_details_of_rust_deprecated() {
    for (stage, marker) in &STAGES[2..] {
        let marker = quote::format_ident!("{marker}");
        let deprecated = quote!(#[deprecated(since = "1.0.0", note = "Use g() instead")]);
        assert_same_r(
            quote!(lifecycle = #stage),
            quote!(#deprecated pub fn f(x: i32) -> i32 { x }),
            &[quote!(#deprecated pub fn f(x: i32) -> #marker<i32> { #marker(x) })],
        );
    }
}

/// Two places that name different stages are an error.
#[test]
fn lifecycle_marker_contradictions() {
    for (attr, item, message) in [
        (
            quote!(lifecycle = "superseded"),
            quote!(
                pub fn f() -> Experimental<i32> {
                    todo!()
                }
            ),
            "the return type says this function is experimental, and its `lifecycle` option that \
             it is superseded",
        ),
        (
            quote!(lifecycle = "stable"),
            quote!(
                pub fn f() -> Result<Defunct<i32>, String> {
                    todo!()
                }
            ),
            "the return type says this function is defunct, and its `lifecycle` option that it is \
             stable",
        ),
        (
            quote!(),
            quote!(
                #[deprecated]
                pub fn f() -> Superseded<i32> {
                    todo!()
                }
            ),
            "`#[deprecated]` says this item is deprecated, and its return type that it is \
             superseded",
        ),
        (
            quote!(),
            quote!(
                pub fn f() -> Experimental<Result<Superseded<i32>, String>> {
                    todo!()
                }
            ),
            "a function has one lifecycle stage, and the return type names experimental and \
             superseded",
        ),
    ] {
        let errors = fn_compile_errors(attr, item);
        assert!(errors[0].starts_with(message), "{errors:?}");
    }
}

/// `AsResult<T, E>` writes what `unwrap_in_r` does: a visible `NULL` for
/// `Ok(())`, which an error-raising function returns invisibly.
#[test]
fn as_result_writes_the_attribute() {
    for (value, error) in [
        (quote!(i32), quote!(String)),
        (quote!(()), quote!(String)),
        (quote!(i32), quote!(())),
        (quote!(Vec<Option<f64>>), quote!(MyError)),
    ] {
        assert_same_r(
            quote!(unwrap_in_r),
            quote!(pub fn f(x: i32) -> Result<#value, #error> { todo!() }),
            &[quote!(pub fn f(x: i32) -> AsResult<#value, #error> { todo!() })],
        );
    }
    assert_same_r(
        quote!(unwrap_in_r, invisible, lifecycle = "experimental"),
        quote!(
            pub fn f(x: i32) -> Result<i32, String> {
                todo!()
            }
        ),
        &[
            quote!(
                pub fn f(x: i32) -> Invisible<Experimental<AsResult<i32, String>>> {
                    todo!()
                }
            ),
            quote!(
                pub fn f(x: i32) -> Experimental<AsResult<Invisible<i32>, String>> {
                    todo!()
                }
            ),
        ],
    );
    // Agreeing with the attribute changes nothing.
    assert_eq!(
        fn_r_wrapper(
            quote!(unwrap_in_r),
            quote!(
                pub fn f(x: i32) -> AsResult<i32, String> {
                    todo!()
                }
            )
        ),
        fn_r_wrapper(
            quote!(unwrap_in_r),
            quote!(
                pub fn f(x: i32) -> Result<i32, String> {
                    todo!()
                }
            )
        )
    );
}

/// The options that need the `Result` for themselves refuse `AsResult` as they
/// refuse `unwrap_in_r`.
#[test]
fn as_result_contradictions() {
    for (attr, option) in [
        (quote!(serialize), "serialize"),
        (quote!(serde_error(tag = "kind")), "serde_error"),
    ] {
        let errors = fn_compile_errors(
            attr,
            quote!(
                pub fn f() -> AsResult<i32, String> {
                    todo!()
                }
            ),
        );
        assert!(
            errors[0].ends_with(&format!("it cannot be combined with `{option}`")),
            "{errors:?}"
        );
    }
}

/// A stage leaves the export alone: a `pub` function is exported at any stage,
/// and `noexport`, `internal` and a private function stay out.
#[test]
fn a_stage_leaves_the_export_alone() {
    let exported = |attr: proc_macro2::TokenStream, item: proc_macro2::TokenStream| {
        fn_r_wrapper(attr, item)
            .lines()
            .any(|line| line == "#' @export")
    };
    for (stage, marker) in STAGES {
        let marker = quote::format_ident!("{marker}");
        let public = quote!(
            pub fn f(x: i32) -> i32 {
                x
            }
        );
        assert!(
            exported(quote!(lifecycle = #stage), public.clone()),
            "{stage}"
        );
        assert!(exported(
            quote!(),
            quote!(pub fn f(x: i32) -> #marker<i32> { #marker(x) })
        ));
        for hidden in [quote!(noexport), quote!(internal)] {
            assert!(
                !exported(quote!(#hidden, lifecycle = #stage), public.clone()),
                "{hidden}, {stage}"
            );
        }
        assert!(!exported(
            quote!(),
            quote!(fn f(x: i32) -> #marker<i32> { #marker(x) })
        ));
        assert!(exported(
            quote!(export),
            quote!(fn f(x: i32) -> #marker<i32> { #marker(x) })
        ));
    }
}
