use super::*;
use std::mem::{align_of, size_of};

// Compile-time regression for #1377. Both vtable slots must accept shims
// that can resume an R exit. Native longjmp alone cannot detect this mismatch.
unsafe extern "C-unwind" fn method(_: *mut c_void, _: i32, _: *const SEXP) -> SEXP {
    unreachable!()
}
unsafe extern "C-unwind" fn owner_method(_: *mut c_void, _: SEXP, _: i32, _: *const SEXP) -> SEXP {
    unreachable!()
}

/// Ensure ABI types have expected sizes and alignments.
///
/// These tests catch accidental ABI breakage.
#[test]
fn test_abi_layout() {
    let _: mx_meth = method;
    let _: mx_owner_meth = owner_method;

    // mx_tag: 16 bytes (2 × u64), 8-byte aligned
    assert_eq!(size_of::<mx_tag>(), 16);
    assert_eq!(align_of::<mx_tag>(), 8);

    // mx_erased: pointer-sized, pointer-aligned
    assert_eq!(size_of::<mx_erased>(), size_of::<*const ()>());
    assert_eq!(align_of::<mx_erased>(), align_of::<*const ()>());

    // mx_base_vtable: 4 fields (2 pointers + mx_tag + usize)
    // On 64-bit: drop(8) + concrete_tag(16) + query(8) + data_offset(8) = 40 bytes
    // Note: actual layout may differ due to padding
    assert!(size_of::<mx_base_vtable>() >= 40);
}

#[test]
fn test_mx_tag_equality() {
    let tag1 = mx_tag::new(1, 2);
    let tag2 = mx_tag::new(1, 2);
    let tag3 = mx_tag::new(1, 3);

    assert_eq!(tag1, tag2);
    assert_ne!(tag1, tag3);
}

/// Verify that data offset computation is alignment-correct for `#[repr(C)]`
/// wrapper structs of the form `{ erased: mx_erased, data: T }`.
///
/// When `T` has stricter alignment than `mx_erased`, padding is inserted.
/// The correct offset is `size_of::<mx_erased>().next_multiple_of(align_of::<T>())`.
#[test]
fn test_wrapper_data_offset_alignment() {
    // Helper: compute what the data offset would be in a
    // #[repr(C)] struct { erased: mx_erased, data: T }
    fn expected_data_offset<T>() -> usize {
        size_of::<mx_erased>().next_multiple_of(align_of::<T>())
    }

    // For types with alignment <= pointer alignment, offset == size_of::<mx_erased>()
    assert_eq!(expected_data_offset::<u8>(), size_of::<mx_erased>());
    assert_eq!(expected_data_offset::<u32>(), size_of::<mx_erased>());
    assert_eq!(expected_data_offset::<u64>(), size_of::<mx_erased>());
    assert_eq!(expected_data_offset::<*const ()>(), size_of::<mx_erased>());

    // For types with alignment > pointer alignment, padding is needed.
    // mx_erased is pointer-sized (8 bytes on 64-bit), so align(16) needs
    // the data at offset 16 (8 bytes of padding after the 8-byte header).
    #[repr(align(16))]
    struct Align16 {
        _data: [u8; 16],
    }
    assert_eq!(expected_data_offset::<Align16>(), 16);

    #[repr(align(32))]
    struct Align32 {
        _data: [u8; 32],
    }
    assert_eq!(expected_data_offset::<Align32>(), 32);

    #[repr(align(64))]
    struct Align64 {
        _data: [u8; 64],
    }
    assert_eq!(expected_data_offset::<Align64>(), 64);

    // Verify against actual repr(C) struct layout using offset_of!
    #[repr(C)]
    struct Wrapper16 {
        erased: mx_erased,
        data: Align16,
    }
    assert_eq!(
        std::mem::offset_of!(Wrapper16, data),
        expected_data_offset::<Align16>()
    );

    #[repr(C)]
    struct Wrapper32 {
        erased: mx_erased,
        data: Align32,
    }
    assert_eq!(
        std::mem::offset_of!(Wrapper32, data),
        expected_data_offset::<Align32>()
    );

    #[repr(C)]
    struct Wrapper64 {
        erased: mx_erased,
        data: Align64,
    }
    assert_eq!(
        std::mem::offset_of!(Wrapper64, data),
        expected_data_offset::<Align64>()
    );
}

/// Verify that the old (buggy) offset computation would fail for over-aligned types.
/// This test documents the bug that was fixed: using `size_of::<mx_erased>()` as the
/// data offset is wrong when `T` has alignment > `align_of::<mx_erased>()`.
#[test]
fn test_old_offset_wrong_for_overaligned() {
    let erased_size = size_of::<mx_erased>();

    #[repr(align(32))]
    struct Align32 {
        _data: [u8; 32],
    }

    #[repr(C)]
    struct Wrapper32 {
        _erased: mx_erased,
        data: Align32,
    }

    let actual_offset = std::mem::offset_of!(Wrapper32, data);

    // The old code used erased_size directly -- this is WRONG for align(32)
    assert_ne!(
        erased_size, actual_offset,
        "size_of::<mx_erased>() should NOT equal the actual data offset for align(32) types"
    );

    // The correct offset accounts for alignment
    assert_eq!(
        actual_offset,
        erased_size.next_multiple_of(align_of::<Align32>())
    );
}

/// `ErasedObject<T>` stores an over-aligned value where its base vtable's
/// `data_offset` says, and the vtable's `drop` (`drop_raw`) drops it once.
#[test]
fn test_erased_object_offset_and_single_drop() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static DROPS: AtomicUsize = AtomicUsize::new(0);

    #[repr(align(64))]
    struct Counted {
        value: u64,
    }
    impl Drop for Counted {
        fn drop(&mut self) {
            DROPS.fetch_add(1, Ordering::SeqCst);
        }
    }

    unsafe extern "C" fn no_query(_: *mut mx_erased, _: mx_tag) -> *const c_void {
        std::ptr::null()
    }
    static BASE: mx_base_vtable = mx_base_vtable {
        drop: ErasedObject::<Counted>::drop_raw,
        concrete_tag: mx_tag::new(1, 2),
        query: no_query,
        data_offset: ErasedObject::<Counted>::DATA_OFFSET,
    };

    assert_eq!(
        ErasedObject::<Counted>::DATA_OFFSET,
        size_of::<mx_erased>().next_multiple_of(align_of::<std::cell::RefCell<Counted>>())
    );
    unsafe {
        let ptr = ErasedObject::into_raw(Counted { value: 42 }, &BASE);
        assert!(std::ptr::eq((*ptr).base, &BASE));
        let base = &*(*ptr).base;
        let data = ptr
            .cast::<u8>()
            .add(base.data_offset)
            .cast::<std::cell::RefCell<Counted>>();
        assert!(data.is_aligned());
        assert_eq!((*data).borrow().value, 42);
        assert_eq!(DROPS.load(Ordering::SeqCst), 0);
        (base.drop)(ptr);
        assert_eq!(DROPS.load(Ordering::SeqCst), 1);
        (base.drop)(std::ptr::null_mut());
        assert_eq!(DROPS.load(Ordering::SeqCst), 1);
    }
}
