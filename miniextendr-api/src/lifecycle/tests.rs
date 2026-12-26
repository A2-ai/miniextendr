use super::*;

/// Rust callers read the value as through `Invisible<T>`.
#[test]
fn stages_are_transparent_wrappers() {
    fn check<M: std::ops::DerefMut<Target = Vec<i32>> + From<Vec<i32>>>(
        into_inner: fn(M) -> Vec<i32>,
    ) {
        let mut marked = M::from(vec![1]);
        marked.push(2);
        assert_eq!(marked.len(), 2);
        assert_eq!(into_inner(marked), vec![1, 2]);
        assert_eq!(size_of::<M>(), size_of::<Vec<i32>>());
    }
    check(Experimental::into_inner);
    check(Superseded::into_inner);
    check(SoftDeprecated::into_inner);
    check(Defunct::into_inner);
}
