#[rustversion::since(1.100)]
use {
    super::RAllocator,
    crate::{RNativeType, RVector, RVectorElement, SexpError, SexpLengthError},
    std::{
        alloc::{AllocError, Allocator, Layout, System},
        cell::Cell,
        ptr::NonNull,
    },
};

/// One private, rooted R buffer, borrowed by allocator-aware collections.
/// Created by `RAllocator::scope` or `RVector::from_push` on Rust 1.100+.
/// Neither a collection nor its allocator can leave the scope or move to a worker.
///
/// ```compile_fail
/// use miniextendr_api::RAllocator;
/// let escaped = RAllocator::scope(128, |a| Vec::<i32, _>::new_in(a));
/// ```
/// ```compile_fail,E0277
/// use miniextendr_api::RAllocator;
/// RAllocator::scope(128, |a| std::thread::scope(|s| {
///     let v = Vec::<u32, _>::new_in(a);
///     s.spawn(move || drop(v));
/// }));
/// ```
/// ```compile_fail,E0277
/// use miniextendr_api::RAllocator;
/// RAllocator::scope(128, |a| std::thread::scope(|s| {
///     let b = Box::new_in(42, a);
///     s.spawn(move || drop(b));
/// }));
/// ```
#[rustversion::since(1.100)]
pub struct RWorkspace {
    base: NonNull<u8>,
    bytes: usize,
    used: Cell<usize>,
    // An output writer can accidentally push too many values. Allow it to
    // finish, then report the actual length instead of aborting on OOM.
    spill: bool,
}

#[rustversion::since(1.100)]
impl RAllocator {
    /// Run `use_buffer` with `bytes` of R-accounted scratch space (Rust 1.100+).
    ///
    /// The budget includes alignment padding. The newest allocation can grow
    /// in place. Earlier holes and padding are reclaimed at scope exit, not
    /// searched for reuse. Use `try_reserve` for variable-sized input: like
    /// any allocator, an infallible request exceeding capacity can abort.
    /// R traces the buffer, **not** any R pointers stored inside it.
    ///
    /// ```no_run
    /// use miniextendr_api::RAllocator;
    /// let total = RAllocator::scope(1024, |a| {
    ///     let mut values = Vec::new_in(a);
    ///     values.extend(1..=64);
    ///     let bias = Box::new_in(2, a);
    ///     values.iter().sum::<i32>() + *bias
    /// })?;
    /// # Ok::<(), miniextendr_api::SexpError>(())
    /// ```
    pub fn scope<U>(
        bytes: usize,
        use_buffer: impl FnOnce(&RWorkspace) -> U,
    ) -> Result<U, SexpError> {
        let count = crate::into_r_error::r_length(bytes)?;
        crate::with_r_thread(|| unsafe {
            // No R calls inside Allocator, including during growth or drop.
            // Keep the uninitialized raw bytes private, never return this SEXP.
            let raw = crate::unwind_protect::call_r_callback(|| {
                crate::sys::Rf_allocVector(crate::SEXPTYPE::RAWSXP, count)
            })?;
            let root = crate::RObject::root(raw);
            let base = NonNull::new_unchecked(u8::dataptr_mut(root.as_sexp()));
            Ok(use_buffer(&RWorkspace {
                base,
                bytes,
                used: Cell::new(0),
                spill: false,
            }))
        })
    }
}

// SAFETY: the two constructors lend only shared references, shorter than
// the unique backing store's root. Cell serializes cursor updates (no R
// calls or callbacks), NonNull keeps this !Send + !Sync. Positive allocations
// occupy disjoint, aligned prefixes; zero-sized ones consume no storage.
#[rustversion::since(1.100)]
unsafe impl Allocator for RWorkspace {
    fn allocate(&self, layout: Layout) -> Result<NonNull<[u8]>, AllocError> {
        if layout.size() == 0 {
            return Ok(NonNull::slice_from_raw_parts(layout.dangling_ptr(), 0));
        }
        let used = self.used.get();
        // SAFETY: used never exceeds bytes. A zero-byte workspace never
        // dereferences its dangling base.
        let next = unsafe { self.base.add(used) };
        let pad = next.as_ptr().align_offset(layout.align());
        if pad > self.bytes - used || layout.size() > self.bytes - used - pad {
            return if self.spill {
                System.allocate(layout)
            } else {
                Err(AllocError)
            };
        }
        self.used.set(used + pad + layout.size());
        Ok(NonNull::slice_from_raw_parts(
            unsafe { next.add(pad) },
            layout.size(),
        ))
    }

    unsafe fn deallocate(&self, ptr: NonNull<u8>, layout: Layout) {
        if layout.size() == 0 {
            return;
        }
        let offset = ptr.addr().get().wrapping_sub(self.base.addr().get());
        if offset >= self.bytes {
            // SAFETY: only System spill allocations are outside the buffer.
            unsafe { System.deallocate(ptr, layout) };
        } else if !self.spill && offset + layout.size() == self.used.get() {
            self.used.set(offset);
        }
    }

    unsafe fn grow(
        &self,
        ptr: NonNull<u8>,
        old: Layout,
        new: Layout,
    ) -> Result<NonNull<[u8]>, AllocError> {
        let offset = ptr.addr().get().wrapping_sub(self.base.addr().get());
        if old.size() != 0
            && offset < self.bytes
            && offset + old.size() == self.used.get()
            && new.size() <= self.bytes - offset
            && ptr.addr().get().is_multiple_of(new.align())
        {
            self.used.set(offset + new.size());
            return Ok(NonNull::slice_from_raw_parts(ptr, new.size()));
        }
        let block = self.allocate(new)?;
        // SAFETY: disjoint new block, at least old.size() bytes. Failure
        // above leaves the old allocation and cursor untouched.
        unsafe {
            ptr.as_ptr()
                .copy_to_nonoverlapping(block.cast().as_ptr(), old.size());
            self.deallocate(ptr, old);
        }
        Ok(block)
    }

    // The provided method allocates first, so shrinking in a full workspace
    // would fail, and `Vec::shrink_to_fit` abort R.
    unsafe fn shrink(
        &self,
        ptr: NonNull<u8>,
        old: Layout,
        new: Layout,
    ) -> Result<NonNull<[u8]>, AllocError> {
        let offset = ptr.addr().get().wrapping_sub(self.base.addr().get());
        if new.size() != 0 && offset < self.bytes && ptr.addr().get().is_multiple_of(new.align()) {
            if !self.spill && offset + old.size() == self.used.get() {
                self.used.set(offset + new.size());
            }
            return Ok(NonNull::slice_from_raw_parts(ptr, new.size()));
        }
        let block = self.allocate(new)?;
        // SAFETY: disjoint new block of new.size() bytes, at most old.size().
        unsafe {
            ptr.as_ptr()
                .copy_to_nonoverlapping(block.cast().as_ptr(), new.size());
            self.deallocate(ptr, old);
        }
        Ok(block)
    }
}

#[rustversion::since(1.100)]
impl<T: RNativeType + RVectorElement> RVector<T> {
    /// Fill a native R vector with `Vec::push` or `extend` (Rust 1.100+).
    /// The writer receives an empty Vec with capacity `len`. Its initial
    /// allocation **is** the final R vector. A different final length is an
    /// error. Growing beyond `len` uses system memory temporarily; returning
    /// to the requested length then copies the initialized values back.
    ///
    /// ```no_run
    /// use miniextendr_api::RVector;
    /// let values = RVector::from_push(4, |out| {
    ///     out.push(1.0);
    ///     out.extend([2.0, 3.0, 4.0]);
    /// })?;
    /// # Ok::<(), miniextendr_api::SexpError>(())
    /// ```
    pub fn from_push(
        len: usize,
        write: impl FnOnce(&mut Vec<T, &RWorkspace>),
    ) -> Result<Self, SexpError> {
        // SAFETY: on success Vec has exactly len initialized Copy elements.
        // Its allocation and all borrows end before publication. Do not copy
        // back into a live allocation: output mode never reissues the first
        // block once the Vec spills, even if the writer uses its allocator.
        unsafe {
            Self::init_native(len, |dst| {
                let arena = RWorkspace {
                    base: NonNull::new_unchecked(dst.cast()),
                    bytes: len * size_of::<T>(),
                    used: Cell::new(0),
                    spill: true,
                };
                let mut values = Vec::with_capacity_in(len, &arena);
                write(&mut values);
                if values.len() != len {
                    return Err(SexpLengthError {
                        expected: len,
                        actual: values.len(),
                    }
                    .into());
                }
                if len != 0 && values.as_ptr() != dst {
                    dst.copy_from_nonoverlapping(values.as_ptr(), len);
                }
                Ok(())
            })
        }
    }
}
