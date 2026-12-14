use super::*;

#[test]
fn growth_replacement_and_panics_keep_exposed_allocations_alive() {
    let mut values = AltrepBuffer::new(vec![1_i32, 2]);
    let old = values.dataptr(true).unwrap();
    values.edit(|v| {
        v[0] = 3;
        v.resize(4096, 9);
    });
    let current = values.dataptr(true).unwrap();
    assert_ne!(old, current);
    unsafe {
        assert_eq!(*old, 1);
        assert_eq!(*current, 3);
    }
    assert_eq!(values.len(), 4096);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        values.edit(|v| {
            v.clear();
            panic!("interrupted edit");
        });
    }));
    assert!(result.is_err());
    unsafe {
        assert_eq!(*old, 1);
        assert_eq!(*current, 3);
    }
    assert!(values.is_empty());
}

#[test]
fn unexposed_edits_reuse_capacity_and_clones_detach() {
    let mut values = AltrepBuffer::new(Vec::<i32>::with_capacity(8));
    let before = values.values.as_ptr();
    values.edit(|v| v.extend([1, 2, 3]));
    assert_eq!(values.values.as_ptr(), before);
    let exposed = values.dataptr(true).unwrap();
    let mut copy = values.clone();
    copy.edit(|v| v[0] = 7);
    unsafe {
        assert_eq!(*exposed, 1);
    }
    assert_eq!(copy.as_slice(), [7, 2, 3]);
    assert!(copy.retired.is_empty());
}

#[test]
fn explicit_release_bounds_retained_storage_across_edits() {
    let mut buffer = AltrepBuffer::new(vec![0_i32; 16_384]);
    for n in 1..=128 {
        let old = buffer.dataptr(true).unwrap();
        // SAFETY: this test is the only user of the current allocation.
        unsafe { *old = n };
        buffer.edit(|v| v.push(n));
        assert_eq!(buffer.retired.len(), 1);
        // SAFETY: the previous allocation is retained until release.
        assert_eq!(unsafe { *old }, n);
        assert_eq!(buffer.as_slice()[0], n);
        // SAFETY: the pointer never left this loop and was last used above.
        unsafe { buffer.release_exposed() };
        assert_eq!(buffer.retired.capacity(), 0);
    }
    assert_eq!(&buffer.as_slice()[16_384..], (1..=128).collect::<Vec<_>>());
}

#[test]
fn releasing_current_exposure_keeps_writes_and_allows_reuse() {
    let mut buffer = AltrepBuffer::new(Vec::<i32>::with_capacity(8));
    buffer.edit(|v| v.push(1));
    let current = buffer.dataptr(true).unwrap();
    // SAFETY: this test owns the only pointer and never uses it after release.
    unsafe {
        *current = 2;
        buffer.release_exposed();
    }
    let before = buffer.as_slice().as_ptr();
    buffer.edit(|v| v.push(3));
    assert_eq!(before, buffer.as_slice().as_ptr());
    assert_eq!(buffer.as_slice(), [2, 3]);
    assert!(buffer.retired.is_empty());

    let read = buffer.dataptr(false).unwrap();
    buffer.edit(|v| v[0] = 4);
    // SAFETY: the new request protects this allocation across the edit.
    assert_eq!(unsafe { *read }, 2);
    assert_eq!(buffer.as_slice(), [4, 3]);
}
