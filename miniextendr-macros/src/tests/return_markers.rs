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
