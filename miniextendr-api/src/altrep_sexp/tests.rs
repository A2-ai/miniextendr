use super::*;

#[test]
fn raw_handles_remain_send_and_sync() {
    fn requires_send_sync<T: Send + Sync>() {}
    requires_send_sync::<SEXP>();
}
