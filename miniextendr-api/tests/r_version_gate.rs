//! `if_r_4_6!` keeps code by miniextendr-api's own `r_4_6` cfg (#1898).
//!
//! This test crate gets the same cfg from the package's build script, so
//! `cfg!(r_4_6)` here tells which branch the macro should have kept. Both
//! forms compile on every R: a build against R 4.4 or 4.5 compiles the
//! `else` branches, one against R 4.6 the others.

miniextendr_api::if_r_4_6! {
    {
        const KEPT: &str = "r_4_6";
    } else {
        const KEPT: &str = "before r_4_6";
    }
}

miniextendr_api::if_r_4_6! {
    // Uses an R 4.6-only item, so it compiles only where the macro keeps it.
    fn missing_state() -> miniextendr_api::DotState<'static> {
        miniextendr_api::DotState::Missing
    }
}

#[test]
fn the_kept_branch_follows_the_build() {
    assert_eq!(KEPT, if cfg!(r_4_6) { "r_4_6" } else { "before r_4_6" });
}

#[cfg(r_4_6)]
#[test]
fn the_item_form_keeps_items_on_r_4_6() {
    assert_eq!(missing_state(), miniextendr_api::DotState::Missing);
}

#[test]
fn the_macro_expands_statements() {
    let mut seen = String::new();
    miniextendr_api::if_r_4_6! {
        {
            seen.push_str("r_4_6");
        } else {
            seen.push_str("before r_4_6");
        }
    }
    assert_eq!(seen, KEPT);
}
