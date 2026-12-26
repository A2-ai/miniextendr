use super::*;

#[test]
fn completed_pages_release_their_slots_before_the_first_child_is_read() {
    crate::tests::with_r_thread(|| unsafe {
        let map = (0..1025_i32)
            .map(|i| (format!("k{i:04}"), i))
            .collect::<BTreeMap<_, _>>();
        let owner = OwnedProtect::new(Altrep(map).into_sexp());
        let x = owner.get();
        x.set_vector_elt(1024, SEXP::nil());
        for i in (512..1024).rev() {
            assert_eq!(x.vector_elt(i).len(), 1);
        }
        LazyList::<i32>::with_altrep_data(x, |list| {
            let pending = list.pending.borrow();
            assert_eq!(pending.live_pages, 1);
            assert_eq!(pending.pages[0].remaining, 512);
            assert_eq!(pending.pages[1].slots.len(), 0);
            assert_eq!(pending.pages[2].slots.len(), 0);
        });
        sys::R_gc();
        let last = x.vector_elt(1023);
        x.set_vector_elt(512, last);
        assert!(sys::DATAPTR_OR_NULL(x).is_null());
        let flat = sys::DATAPTR_RO(x).cast::<SEXP>();
        assert_eq!(*flat.add(512), last);
        assert_eq!(*flat.add(1023), last);
        assert!((*flat.add(1024)).is_nil());
        LazyList::<i32>::with_altrep_data(x, |list| {
            assert_eq!(list.pending.borrow().pages.capacity(), 0);
        });
    });
}
