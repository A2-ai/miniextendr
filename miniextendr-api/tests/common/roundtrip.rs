/// Exercise R's actual save and restore dispatch, not a Rust codec directly.
pub fn roundtrip(x: &miniextendr_api::OwnedProtect) -> miniextendr_api::OwnedProtect {
    use miniextendr_api::{OwnedProtect, SEXP, expression::RCall};
    // SAFETY: all callers run on R's thread. Drop the byte stream root before
    // protecting the result, with no intervening allocations on R's heap.
    unsafe {
        let bytes = OwnedProtect::new(
            RCall::new("serialize")
                .arg(x.get())
                .arg(SEXP::nil())
                .eval_base()
                .unwrap(),
        );
        let restored = RCall::new("unserialize")
            .arg(bytes.get())
            .eval_base()
            .unwrap();
        drop(bytes);
        OwnedProtect::new(restored)
    }
}
