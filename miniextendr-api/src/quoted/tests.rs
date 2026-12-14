use super::*;

#[test]
fn markers_hold_only_the_capture_and_its_parts() {
    // Quoted caches the expression and environment and borrows the
    // original capture list for forwarding through a trait View.
    assert_eq!(
        std::mem::size_of::<Quoted<'static>>(),
        2 * std::mem::size_of::<SEXP>() + std::mem::size_of::<&SEXP>()
    );
    assert_eq!(
        std::mem::size_of::<Quosure<'static>>(),
        3 * std::mem::size_of::<SEXP>()
    );
}
