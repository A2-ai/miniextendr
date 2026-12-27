//! Comprehensive tests for RAllocator
//!
//! All scenarios are run inside a single test to ensure R API calls stay on the
//! thread that initialized R (required for main-thread-only R APIs).

use crate::r_test_utils;

use miniextendr_api::allocator::RAllocator;
use std::alloc::{GlobalAlloc, Layout};

#[test]
fn allocator_suite() {
    r_test_utils::with_r_thread(|| unsafe {
        // SAFETY: R is initialized on the R test thread.
        test_various_sizes();
        test_various_alignments();
        test_zero_size();
        test_realloc_grow();
        test_realloc_shrink();
        test_realloc_same_size();
        test_realloc_null_ptr();
        test_realloc_to_zero();
        test_multiple_allocations();
        test_stress_realloc();
        test_multiple_threads_sequential();
        test_default_stack_threads_sequential();
    });
}

unsafe fn test_various_sizes() {
    unsafe {
        for size_pow in 0..=16 {
            let size = 1usize << size_pow;
            let layout = Layout::from_size_align(size, 8).unwrap();
            let ptr = RAllocator.alloc(layout);
            assert!(!ptr.is_null(), "alloc failed for size {}", size);
            assert_eq!(
                ptr.align_offset(8),
                0,
                "alignment violated for size {}",
                size
            );

            let slice = std::slice::from_raw_parts_mut(ptr, size);
            for (i, slot) in slice.iter_mut().enumerate() {
                *slot = (i % 256) as u8;
            }
            for (i, &val) in slice.iter().enumerate() {
                assert_eq!(val, (i % 256) as u8, "data corrupted at {}", i);
            }
            RAllocator.dealloc(ptr, layout);
        }
    }
}

unsafe fn test_various_alignments() {
    unsafe {
        for align_pow in 0..=8 {
            let align = 1usize << align_pow;
            let size = align * 4;
            let layout = Layout::from_size_align(size, align).unwrap();
            let ptr = RAllocator.alloc(layout);
            assert!(!ptr.is_null(), "alloc failed for align {}", align);
            assert_eq!(
                ptr.align_offset(align),
                0,
                "pointer {:p} not aligned to {}",
                ptr,
                align
            );
            std::ptr::write_bytes(ptr, 0xAA, size);
            let slice = std::slice::from_raw_parts(ptr, size);
            for (i, &val) in slice.iter().enumerate() {
                assert_eq!(val, 0xAA, "data mismatch at {}", i);
            }
            RAllocator.dealloc(ptr, layout);
        }
    }
}

unsafe fn test_zero_size() {
    unsafe {
        let layout = Layout::from_size_align(0, 1).unwrap();
        let ptr = RAllocator.alloc(layout);
        assert!(ptr.is_null(), "zero-size alloc should return null");
        RAllocator.dealloc(ptr, layout);
    }
}

unsafe fn test_realloc_grow() {
    unsafe {
        let layout = Layout::from_size_align(64, 8).unwrap();
        let ptr = RAllocator.alloc(layout);
        assert!(!ptr.is_null());
        let slice = std::slice::from_raw_parts_mut(ptr, 64);
        for (i, slot) in slice.iter_mut().enumerate() {
            *slot = i as u8;
        }
        let new_ptr = RAllocator.realloc(ptr, layout, 128);
        assert!(!new_ptr.is_null());
        assert_eq!(new_ptr.align_offset(8), 0);
        let slice = std::slice::from_raw_parts(new_ptr, 64);
        for (i, &val) in slice.iter().enumerate() {
            assert_eq!(val, i as u8);
        }
        let new_layout = Layout::from_size_align(128, 8).unwrap();
        RAllocator.dealloc(new_ptr, new_layout);
    }
}

unsafe fn test_realloc_shrink() {
    unsafe {
        let layout = Layout::from_size_align(128, 8).unwrap();
        let ptr = RAllocator.alloc(layout);
        let slice = std::slice::from_raw_parts_mut(ptr, 128);
        for (i, slot) in slice.iter_mut().enumerate() {
            *slot = (i % 256) as u8;
        }
        let new_ptr = RAllocator.realloc(ptr, layout, 64);
        assert!(!new_ptr.is_null());
        let slice = std::slice::from_raw_parts(new_ptr, 64);
        for (i, &val) in slice.iter().enumerate() {
            assert_eq!(val, (i % 256) as u8);
        }
        let new_layout = Layout::from_size_align(64, 8).unwrap();
        RAllocator.dealloc(new_ptr, new_layout);
    }
}

unsafe fn test_realloc_same_size() {
    unsafe {
        let layout = Layout::from_size_align(64, 8).unwrap();
        let ptr = RAllocator.alloc(layout);
        let slice = std::slice::from_raw_parts_mut(ptr, 64);
        for slot in slice.iter_mut() {
            *slot = 0xFF;
        }
        let new_ptr = RAllocator.realloc(ptr, layout, 64);
        assert_eq!(ptr, new_ptr);
        let slice = std::slice::from_raw_parts(new_ptr, 64);
        assert!(slice.iter().all(|&v| v == 0xFF));
        RAllocator.dealloc(new_ptr, layout);
    }
}

unsafe fn test_realloc_null_ptr() {
    unsafe {
        let layout = Layout::from_size_align(64, 8).unwrap();
        let ptr = RAllocator.realloc(std::ptr::null_mut(), layout, 64);
        assert!(!ptr.is_null());
        assert_eq!(ptr.align_offset(8), 0);
        RAllocator.dealloc(ptr, layout);
    }
}

unsafe fn test_realloc_to_zero() {
    unsafe {
        let layout = Layout::from_size_align(64, 8).unwrap();
        let ptr = RAllocator.alloc(layout);
        let new_ptr = RAllocator.realloc(ptr, layout, 0);
        assert!(new_ptr.is_null());
    }
}

unsafe fn test_multiple_allocations() {
    unsafe {
        let mut ptrs = Vec::new();
        for i in 1..=100 {
            let size = i * 16;
            let layout = Layout::from_size_align(size, 8).unwrap();
            let ptr = RAllocator.alloc(layout);
            assert!(!ptr.is_null());
            let slice = std::slice::from_raw_parts_mut(ptr, size);
            for slot in slice.iter_mut() {
                *slot = (i % 256) as u8;
            }
            ptrs.push((ptr, layout, i as u8));
        }
        for (ptr, layout, marker) in &ptrs {
            let slice = std::slice::from_raw_parts(*ptr, layout.size());
            assert!(slice.iter().all(|&v| v == *marker));
        }
        for (ptr, layout, _) in ptrs.into_iter().rev() {
            RAllocator.dealloc(ptr, layout);
        }
    }
}

unsafe fn test_stress_realloc() {
    unsafe {
        let mut ptr = RAllocator.alloc(Layout::from_size_align(16, 8).unwrap());
        let mut current_size = 16;
        let mut layout = Layout::from_size_align(16, 8).unwrap();
        let slice = std::slice::from_raw_parts_mut(ptr, 16);
        for (i, slot) in slice.iter_mut().enumerate() {
            *slot = i as u8;
        }
        for _ in 0..10 {
            let new_size = current_size * 2;
            ptr = RAllocator.realloc(ptr, layout, new_size);
            assert!(!ptr.is_null());
            let slice = std::slice::from_raw_parts_mut(ptr, new_size);
            let (prefix, suffix) = slice.split_at_mut(current_size);
            for (i, &val) in prefix.iter().enumerate() {
                assert_eq!(val, (i % 256) as u8);
            }
            for (i, slot) in suffix.iter_mut().enumerate() {
                *slot = ((current_size + i) % 256) as u8;
            }
            current_size = new_size;
            layout = Layout::from_size_align(new_size, 8).unwrap();
        }
        RAllocator.dealloc(ptr, layout);
    }
}

unsafe fn test_multiple_threads_sequential() {
    unsafe {
        for thread_id in 0..4 {
            let layout = Layout::from_size_align(256, 16).unwrap();
            let ptr = RAllocator.alloc(layout);
            assert!(!ptr.is_null(), "alloc failed {}", thread_id);
            assert_eq!(ptr.align_offset(16), 0, "alignment failed {}", thread_id);
            let slice = std::slice::from_raw_parts_mut(ptr, 256);
            for (i, slot) in slice.iter_mut().enumerate() {
                *slot = ((thread_id * 100 + i) % 256) as u8;
            }
            for (i, &val) in slice.iter().enumerate() {
                let expected = ((thread_id * 100 + i) % 256) as u8;
                assert_eq!(val, expected, "data corrupted {}", thread_id);
            }
            RAllocator.dealloc(ptr, layout);
        }
    }
}

unsafe fn test_default_stack_threads_sequential() {
    unsafe {
        for thread_id in 0..4 {
            let layout = Layout::from_size_align(128, 8).unwrap();
            let ptr = RAllocator.alloc(layout);
            assert!(!ptr.is_null(), "alloc failed {}", thread_id);
            assert_eq!(ptr.align_offset(8), 0, "alignment failed {}", thread_id);
            let slice = std::slice::from_raw_parts_mut(ptr, 128);
            for (i, slot) in slice.iter_mut().enumerate() {
                *slot = ((thread_id * 50 + i) % 256) as u8;
            }
            for (i, &val) in slice.iter().enumerate() {
                let expected = ((thread_id * 50 + i) % 256) as u8;
                assert_eq!(val, expected, "data corrupted {}", thread_id);
            }
            RAllocator.dealloc(ptr, layout);
        }
    }
}

#[rustversion::since(1.100)]
#[test]
fn workspace_growth_overflow_and_reuse() {
    use miniextendr_api::sys;
    use std::alloc::Allocator;
    use std::cell::Cell;

    #[repr(align(512))]
    struct Aligned(u64);
    struct CountDrop<'a>(&'a Cell<usize>);
    impl Drop for CountDrop<'_> {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    r_test_utils::with_r_thread(|| {
        let count = Cell::new(0);
        RAllocator::scope(8192, |a| {
            let empty = Layout::from_size_align(0, 4096).unwrap();
            let z = a.allocate(empty).unwrap();
            assert_eq!(z.len(), 0);
            assert_eq!(z.cast::<u8>().addr().get() % 4096, 0);
            unsafe { a.deallocate(z.cast(), empty) };
            let boxed = Box::new_in(Aligned(42), a);
            assert_eq!((&raw const *boxed).addr() % 512, 0);
            let mut v = Vec::new_in(a);
            v.push(0u32);
            let first = v.as_ptr();
            for i in 1..512 {
                v.push(i);
            }
            assert_eq!(v.as_ptr(), first);
            unsafe { sys::R_gc() };
            assert_eq!(boxed.0, 42);
            assert!(v.iter().copied().eq(0..512));
            let blocker = Box::new_in(CountDrop(&count), a);
            v.push(512);
            assert_ne!(v.as_ptr(), first);
            assert!(v.iter().copied().eq(0..513));
            drop(blocker);
            assert_eq!(count.get(), 1);
            drop(v);
            let mut drops = Vec::new_in(a);
            for _ in 0..64 {
                drops.push(CountDrop(&count));
            }
            unsafe { sys::R_gc() };
        })
        .unwrap();
        assert_eq!(count.get(), 65);
        RAllocator::scope(0, |a| {
            let mut v = Vec::<u32, _>::new_in(a);
            v.extend(0..100);
            assert!(v.iter().copied().eq(0..100));
            let _zst = Box::new_in((), a);
        })
        .unwrap();
        // A Vec that outgrows the buffer moves to system memory. The other
        // blocks stay in place, and the freed space is lent again.
        count.set(0);
        RAllocator::scope(64, |a| {
            let kept = Box::new_in(7u64, a);
            let mut v = Vec::with_capacity_in(6, a);
            v.extend(0..6u64);
            let first = v.as_ptr();
            v.extend(6..1000);
            assert_ne!(v.as_ptr(), first);
            unsafe { sys::R_gc() };
            assert!(v.iter().copied().eq(0..1000));
            assert_eq!(*kept, 7);
            let again = Box::new_in(9u64, a);
            assert_eq!(&raw const *again, first);
            let mut drops = Vec::new_in(a);
            for _ in 0..64 {
                drops.push(CountDrop(&count));
            }
            v.truncate(2);
            v.shrink_to_fit();
            assert_eq!(*v, [0, 1]);
        })
        .unwrap();
        assert_eq!(count.get(), 64);
        assert!(RAllocator::scope(usize::MAX, |_| unreachable!()).is_err());
    });
}

#[rustversion::since(1.100)]
#[test]
fn push_into_the_published_r_allocation() {
    use miniextendr_api::{RNativeType, RVector, SexpError, SexpExt, sys};
    r_test_utils::with_r_thread(|| {
        let mut addr = 0;
        let values = RVector::<f64>::from_push(1024, |out| {
            assert_eq!(out.len(), 0);
            assert_eq!(out.capacity(), 1024);
            addr = out.as_ptr().addr();
            out.extend((0..1024).map(f64::from));
            unsafe { sys::R_gc() };
        })
        .unwrap();
        unsafe { sys::R_gc() };
        assert!(!values.as_sexp().is_altrep());
        assert_eq!(unsafe { f64::dataptr_mut(values.as_sexp()) }.addr(), addr);
        assert_eq!(values.get(1023).unwrap(), 1023.0);
        for (len, actual) in [(0, 1), (3, 2), (4, 5)] {
            let err = RVector::<i32>::from_push(len, |out| out.resize(actual, 1));
            assert!(
                matches!(err, Err(SexpError::Length(e)) if e.actual==actual && e.expected==len)
            );
        }
        let mut called = false;
        let empty = RVector::<u8>::from_push(0, |out| {
            called = true;
            assert!(out.is_empty());
        })
        .unwrap();
        assert!(called && empty.is_empty());
        let spilled = RVector::<i32>::from_push(2, |out| {
            out.extend([3, 5, 7]);
            out.pop();
        })
        .unwrap();
        assert_eq!(Vec::try_from(&spilled).unwrap(), [3, 5]);
    });
}

#[rustversion::since(1.100)]
#[test]
fn shrinking_keeps_the_block() {
    use miniextendr_api::{RAllocator, RVector};
    use std::alloc::{Allocator, Layout};

    r_test_utils::with_r_thread(|| {
        RAllocator::scope(64, |a| {
            let full = Layout::from_size_align(64, 1).unwrap();
            let small = Layout::from_size_align(3, 1).unwrap();
            let p = a.allocate(full).unwrap().cast::<u8>();
            // SAFETY: a live block of this allocator and its own layout.
            let q = unsafe { a.shrink(p, full, small) }.unwrap();
            assert_eq!(q.cast::<u8>(), p);
            // The tail is free again.
            let tail = Layout::from_size_align(61, 1).unwrap();
            let t = a.allocate(tail).unwrap().cast::<u8>();
            assert_eq!(t.addr().get(), p.addr().get() + 3);
        })
        .unwrap();
        // Shrinking the output keeps it in the R vector.
        let values = RVector::from_push(4, |out| {
            out.extend([1, 2]);
            out.shrink_to_fit();
            out.extend([3, 4]);
        })
        .unwrap();
        assert!(values.iter().map(Result::unwrap).eq(1..=4));
    });
}
