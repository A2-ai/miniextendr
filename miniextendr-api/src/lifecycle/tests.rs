use super::*;

/// Rust callers read the value as through `Invisible<T>`.
#[test]
fn stages_are_transparent_wrappers() {
    fn check<M: std::ops::DerefMut<Target = Vec<i32>> + From<Vec<i32>>>(value: fn(M) -> Vec<i32>) {
        let mut marked = M::from(vec![1]);
        marked.push(2);
        assert_eq!(marked.len(), 2);
        assert_eq!(value(marked), vec![1, 2]);
        assert_eq!(size_of::<M>(), size_of::<Vec<i32>>());
    }
    check(|m: Experimental<_>| m.0);
    check(|m: Superseded<_>| m.0);
    check(|m: SoftDeprecated<_>| m.0);
    check(|m: Defunct<_>| m.0);
}
