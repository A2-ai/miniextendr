//! One ALTREP class per output family. The function is erased once at construction,
//! not per element, and never holds the input root: R traces the source sidecar.
use super::{BLOCK, ElementErrors, RVector, RVectorElement, copy_range};
use crate::altrep::RegisterAltrep;
use crate::altrep_data::AltrepRead;
use crate::altrep_data::{
    AltComplexData, AltIntegerData, AltLogicalData, AltRawData, AltRealData, AltrepLen, Logical,
};
use crate::externalptr::Sidecar;
use crate::{IntoR, OwnedProtect, RLogical, RNativeType, Rcomplex, SEXP, SexpError, SexpExt};
use std::any::{Any, TypeId};
use std::cell::Cell;
use std::collections::{BTreeMap, btree_map::Entry};
use std::convert::Infallible;
use std::fmt::Display;
use std::rc::Rc;

impl<T: super::LazyElement> RVector<T> {
    /// Lazily transform atomic, character or list elements into atomic slots.
    /// No input values are read here.
    ///
    /// `f` must be deterministic: R may request indices repeatedly, in any
    /// order, and cache the result. Native slots include R's NA sentinels;
    /// an `Option<T>` element instead passes `None` for NA (not ordinary NaN).
    /// The result is a plain, unnamed ALTREP vector. An `Option<i32>` result
    /// always uses doubles to keep `Some(i32::MIN)` distinct from `None`.
    ///
    /// ```no_run
    /// # use miniextendr_api::RVector;
    /// fn roots(x: RVector<Option<f64>>) -> RVector<Option<f64>> {
    ///     x.map(|v| v.map(f64::sqrt))
    /// }
    /// ```
    ///
    /// Consecutive maps can run in a single ALTREP read. Intermediate
    /// handles remain valid; materializing one makes its buffer authoritative.
    /// Keep captures to owned Rust data: R cannot trace a captured Rust root.
    /// Serialization writes the values, not the closure.
    ///
    /// ```no_run
    /// # use miniextendr_api::RVector;
    /// fn squares(x: RVector<f64>) -> RVector<f64> {
    ///     x.map(|value| value * value)
    /// }
    /// ```
    pub fn map<U: MapElement>(&self, f: impl Fn(T) -> U + 'static) -> RVector<U> {
        self.try_map(move |value| Ok::<_, Infallible>(f(value)))
    }

    /// Transform only requested positions, reporting errors when R reads them.
    ///
    /// Construction neither reads nor validates values. A failed position does
    /// not count as NA or prevent a later position from being read. Each region
    /// reports its failing positions together (one-based). Like [`Self::map`],
    /// this needs a deterministic, replayable closure: repeated reads can run
    /// it again. The input is traced by R; capture only owned Rust data.
    /// Use [`Self::try_lazy`] for one-pass generation with cached results.
    ///
    /// ```no_run
    /// # use miniextendr_api::RVector;
    /// fn roots(x: &RVector<f64>) -> RVector<f64> {
    ///     x.try_map(|v| if v < 0.0 { Err("negative input") } else { Ok(v.sqrt()) })
    /// }
    /// ```
    pub fn try_map<U: MapElement, E: Display>(
        &self,
        f: impl Fn(T) -> Result<U, E> + 'static,
    ) -> RVector<U> {
        let map = Unary::<T, _> {
            apply: move |v| {
                f(v).map(U::encode)
                    .map_err(|e| SexpError::from(e.to_string()))
            },
            input: std::marker::PhantomData,
        };
        // SAFETY: self roots the admitted T slots. R traces the source sidecar.
        unsafe { U::mapped(self.as_sexp(), self.len(), map) }
    }
}

struct Unary<T, F> {
    apply: F,
    input: std::marker::PhantomData<fn(T)>,
}

impl<T: super::LazyElement, S: RNativeType, F: Fn(T) -> Result<S, SexpError> + 'static> Fill<S>
    for Unary<T, F>
{
    fn read_into(&self, x: SEXP, start: usize, dst: &mut [S], report: &mut Report<'_>) {
        // SAFETY: try_map attaches the T source; the enclosing reader roots it.
        unsafe {
            T::visit(x, start, dst, |i, value, slot| {
                match value.and_then(&self.apply) {
                    Ok(v) => *slot = v,
                    Err(e) => report.push(i, e),
                }
            })
        }
    }

    fn with_scalar(&self, x: SEXP, visit: &mut dyn FnMut(&Scalar<'_, S>)) -> bool {
        // SAFETY: same source and lifetime as read_into. Each step still
        // encodes and decodes the intermediate slot, including NA values.
        unsafe { T::with_scalar(x, &mut |read| visit(&|i| read(i).and_then(&self.apply))) }
    }
}

impl<T: MapElement> RVector<T> {
    fn zip_len<V>(&self, other: &RVector<V>, op: &str) -> Result<usize, SexpError> {
        match (self.len(), other.len()) {
            (1, n) | (n, 1) => Ok(n),
            (n, m) if n == m => Ok(n),
            (n, m) => {
                Err(format!("{op} requires equal lengths or a scalar, got {n} and {m}").into())
            }
        }
    }

    fn same_input<V: MapElement>(&self, other: &RVector<V>) -> bool {
        TypeId::of::<T>() == TypeId::of::<V>() && self.as_sexp() == other.as_sexp()
    }

    /// Combine native slots lazily. Equal lengths pair by index. A length-one
    /// input broadcasts to the other length (including zero); other unequal
    /// lengths are errors. No truncation or partial recycling. Like [`Self::map`],
    /// the result is unnamed and `f` must be replayable and handle NA itself.
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// fn add(x: RVector<f64>, y: RVector<f64>) -> Result<RVector<f64>, SexpError> {
    ///     x.zip_map(&y, |a, b| a + b)
    /// }
    /// ```
    pub fn zip_map<V: MapElement, U: MapElement>(
        &self,
        other: &RVector<V>,
        f: impl Fn(T, V) -> U + 'static,
    ) -> Result<RVector<U>, SexpError> {
        self.try_zip_map(other, move |a, b| Ok::<_, Infallible>(f(a, b)))
    }

    /// Pair by position or broadcast a scalar, as in [`Self::zip_map`].
    /// A length mismatch fails immediately. Only requested pairs run `f`;
    /// failures are reported at one-based output positions when read, not as NA.
    /// The closure must be replayable; see [`Self::try_map`].
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// fn ratio(x: &RVector<f64>, y: &RVector<f64>) -> Result<RVector<f64>, SexpError> {
    ///     x.try_zip_map(y, |a, b| {
    ///         if b == 0.0 { Err("zero divisor") } else { Ok(a / b) }
    ///     })
    /// }
    /// ```
    pub fn try_zip_map<V: MapElement, U: MapElement, E: Display>(
        &self,
        other: &RVector<V>,
        f: impl Fn(T, V) -> Result<U, E> + 'static,
    ) -> Result<RVector<U>, SexpError> {
        let len = self.zip_len(other, "zip_map")?;
        let left_scalar = self.len() == 1;
        let right_scalar = other.len() == 1;
        let shared = self.same_input(other);
        self.map_pair(other, len, move |x, y, start, dst, report| {
            // Keep one diagnostic for the entire requested region, not one
            // per scratch block. Neither failed input masks the other.
            let mut pair = |i,
                            a: &Result<T, SexpError>,
                            b: &Result<V, SexpError>,
                            slot: &mut U::Raw| match (a, b) {
                (Ok(a), Ok(b)) => match f(*a, *b) {
                    Ok(v) => *slot = U::encode(v),
                    Err(e) => report.push(i, e.to_string().into()),
                },
                // Only the terminal pair needs both labels for the same
                // error. Duplicating it at each layer grows exponentially.
                (Err(e), _) if shared && matches!(report, Report::Slots(_)) => {
                    report.push(i, e.clone());
                }
                _ => pair_errors(a, b, |e| report.push(i, e)),
            };
            // A self-pair must read once per position, not double the work
            // at every layer. Different decoders still need separate visits.
            if shared {
                x.visit::<T, _>(start, dst, |i, a, slot| {
                    // The exact type check above folds away at monomorphization.
                    let b = (&a as &dyn Any)
                        .downcast_ref::<Result<V, SexpError>>()
                        .unwrap();
                    pair(i, &a, b, slot);
                });
            } else if left_scalar {
                let a = x.try_one(0);
                y.visit::<V, _>(start, dst, |i, b, slot| pair(i, &a, &b, slot));
            } else if right_scalar {
                let b = y.try_one(0);
                x.visit::<T, _>(start, dst, |i, a, slot| pair(i, &a, &b, slot));
            } else if dst.len() == 1 {
                pair(start, &x.try_one(start), &y.try_one(start), &mut dst[0]);
            } else {
                let mut lhs = [T::Raw::R_NA; BLOCK];
                let mut rhs = [V::Raw::R_NA; BLOCK];
                for (chunk, out) in dst.chunks_mut(BLOCK).enumerate() {
                    let offset = start + chunk * BLOCK;
                    let mut left = x.read_region::<T>(offset, &mut lhs[..out.len()]);
                    let mut right = y.read_region::<V>(offset, &mut rhs[..out.len()]);
                    // Clean producer blocks still need both codecs: an admitted
                    // R slot can fail conversion even when its producer succeeded.
                    if left.0.is_empty() && right.0.is_empty() {
                        for (i, slot) in out.iter_mut().enumerate() {
                            pair(offset + i, &T::decode(lhs[i]), &V::decode(rhs[i]), slot);
                        }
                        continue;
                    }
                    for (i, slot) in out.iter_mut().enumerate() {
                        pair(
                            offset + i,
                            &left.decode::<T>(offset + i, lhs[i]),
                            &right.decode::<V>(offset + i, rhs[i]),
                            slot,
                        );
                    }
                }
            }
        })
    }

    /// Reduce two vectors in position order without building a mapped vector.
    /// Lengths must match or one side must be a scalar, as for [`Self::zip_map`].
    /// Each input supplies up to 256 slots at a time, outside the reducer. A
    /// broadcast scalar is read once. The reducer can borrow, move a non-`Copy`
    /// accumulator or call R. Use [`Self::iter`] for element-at-a-time reads.
    ///
    /// As in [`Self::try_fold`], a reducer error stops immediately. Recoverable
    /// input errors are collected across blocks without resuming the reducer.
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// fn dot(x: &RVector<f64>, y: &RVector<f64>) -> Result<f64, SexpError> {
    ///     x.try_zip_fold(y, 0.0, |sum, a, b| Ok(sum + a * b))
    /// }
    /// ```
    pub fn try_zip_fold<V: MapElement, A>(
        &self,
        other: &RVector<V>,
        init: A,
        mut reduce: impl FnMut(A, T, V) -> Result<A, SexpError>,
    ) -> Result<A, SexpError> {
        let len = self.zip_len(other, "try_zip_fold")?;
        if self.same_input(other) {
            return self.try_fold(init, |acc, a| {
                // The exact type test folds away at monomorphization.
                let b = *(&a as &dyn Any).downcast_ref::<V>().unwrap();
                reduce(acc, a, b)
            });
        }
        let mut left = FoldInput::new(self);
        let mut right = FoldInput::new(other);
        let mut errors = ElementErrors::default();
        let mut valid = true;
        let mut acc = init;
        for start in (0..len).step_by(BLOCK) {
            let n = BLOCK.min(len - start);
            valid &= left.read(start, n)?;
            valid &= right.read(start, n)?;
            // In a clean block the slot types alone determine decoding. Keep
            // producer diagnostics and broadcast bookkeeping out of this loop.
            let mut range = 0..n;
            if valid {
                for i in range.by_ref() {
                    match (T::decode(left.slots[i]), V::decode(right.slots[i])) {
                        (Ok(a), Ok(b)) => acc = reduce(acc, a, b)?,
                        (a, b) => {
                            pair_errors(&a, &b, |e| errors.push(start + i, e));
                            valid = false;
                            break;
                        }
                    }
                }
            }
            for i in range {
                pair_errors(&left.decode(start, i), &right.decode(start, i), |e| {
                    errors.push(start + i, e)
                });
            }
        }
        errors.into_result(acc, "element")
    }

    // Both binary transforms use the same R-visible edges for collection
    // and mutable-borrow preflight. Never capture either Rust root in read.
    fn map_pair<V: MapElement, U: MapElement>(
        &self,
        other: &RVector<V>,
        len: usize,
        read: impl Fn(Source, Source, usize, &mut [U::Raw], &mut Report<'_>) + 'static,
    ) -> Result<RVector<U>, SexpError> {
        let same = self.as_sexp() == other.as_sexp();
        let inputs;
        let source = if same {
            self.as_sexp()
        } else {
            inputs = unsafe {
                OwnedProtect::new(crate::unwind_protect::call_r_callback(|| {
                    SEXP::alloc_list(2)
                })?)
            };
            inputs.get().set_vector_elt(0, self.as_sexp());
            inputs.get().set_vector_elt(1, other.as_sexp());
            inputs.get()
        };
        let fill = move |source: SEXP, start, dst: &mut [U::Raw], report: &mut Report<'_>| {
            let (x, y) = if same {
                (source, source)
            } else {
                (source.vector_elt(0), source.vector_elt(1))
            };
            read(Source(x), Source(y), start, dst, report);
        };
        // SAFETY: self or inputs roots the source until the sidecar adopts
        // it. The private fill uses the same representation chosen above.
        Ok(unsafe { U::mapped(source, len, fill) })
    }

    /// Append the values of `other` lazily. Unlike chaining two iterators,
    /// a read in the second input never needs to advance through the first.
    /// A one-pass provider may still generate a prefix within its own input.
    ///
    /// Like [`Self::map`], the result is unnamed and unclassed. Nullable
    /// integers use doubles, even if one of the inputs is empty.
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// fn join(x: &RVector<f64>, y: &RVector<f64>) -> Result<RVector<f64>, SexpError> {
    ///     x.chain(y)
    /// }
    /// ```
    pub fn chain(&self, other: &Self) -> Result<Self, SexpError> {
        let split = self.len();
        // Two admitted R lengths fit usize even on 32-bit R (2 * INT_MAX).
        let len = split + other.len();
        crate::into_r_error::r_length(len)?;
        self.map_pair(other, len, move |x, y, start, dst, report| {
            let (left, right) = dst.split_at_mut(split.saturating_sub(start).min(dst.len()));
            for (source, base, out) in [(x, 0, left), (y, split, right)] {
                if !out.is_empty() {
                    source.visit::<T, _>(start.saturating_sub(base), out, |i, value, slot| {
                        match value {
                            Ok(v) => *slot = T::encode(v),
                            Err(e) => report.push(base + i, e),
                        }
                    });
                }
            }
        })
    }
}

fn pair_errors<T, V>(
    a: &Result<T, SexpError>,
    b: &Result<V, SexpError>,
    mut push: impl FnMut(SexpError),
) {
    if let Err(e) = a {
        push(format!("left input: {}", e.r_reason(false)).into());
    }
    if let Err(e) = b {
        push(format!("right input: {}", e.r_reason(false)).into());
    }
}

// Keep only private Rust slots across calls to the reducer. A scalar uses
// slot zero throughout, including its original diagnostic if it failed.
struct FoldInput<'a, T: MapElement> {
    vector: &'a RVector<T>,
    slots: [T::Raw; BLOCK],
    failed: Rejected,
}

impl<'a, T: MapElement> FoldInput<'a, T> {
    fn new(vector: &'a RVector<T>) -> Self {
        Self {
            vector,
            slots: [T::Raw::R_NA; BLOCK],
            failed: Rejected::default(),
        }
    }

    fn read(&mut self, start: usize, n: usize) -> Result<bool, SexpError> {
        let scalar = self.vector.len() == 1;
        if !scalar || start == 0 {
            let slots = &mut self.slots[..if scalar { 1 } else { n }];
            // SAFETY: vector roots the admitted range; slots are private.
            self.failed = unsafe { Rejected::read::<T>(self.vector.as_sexp(), start, slots)? };
            if scalar {
                let value = self.slots[0];
                self.slots[1..].fill(value);
            }
        }
        Ok(self.failed.0.is_empty())
    }

    fn decode(&mut self, start: usize, i: usize) -> Result<T, SexpError> {
        if self.vector.len() == 1 {
            return match self.failed.0.get(&0) {
                Some(e) => Err(e.clone()),
                None => T::decode(self.slots[0]),
            };
        }
        self.failed.decode::<T>(start + i, self.slots[i])
    }
}

/// Atomic outputs of [`RVector::map`] and both sides of [`RVector::zip_map`]: native
/// slots (including transparent newtypes), `bool`, `Option<i32>`, `Option<f64>`,
/// `Option<Rcomplex>`, `Option<RLogical>` and `Option<bool>`.
pub trait MapElement: RVectorElement + Codec {}
impl<T: RVectorElement + Codec> MapElement for T {}

// A reader interprets slots, never an R buffer as an array of Rust Options.
pub trait Codec: Copy {
    type Raw: Physical;
    fn encode(value: Self) -> Self::Raw;
    fn decode(slot: Self::Raw) -> Result<Self, SexpError>;

    /// # Safety
    /// The source is rooted, checked for Self and the range was admitted.
    /// The destination is private. Bound temporary storage, not its length.
    unsafe fn fill(source: SEXP, start: usize, dst: &mut [Self::Raw]) -> Result<(), SexpError> {
        unsafe { copy_range(source, start, dst.as_mut_ptr(), dst.len()) }
    }

    /// # Safety
    /// `source` is rooted through construction. The fill closure may access
    /// it only while the bridge holds the owner and only at admitted indices.
    unsafe fn mapped(source: SEXP, len: usize, fill: impl Fill<Self::Raw>) -> RVector<Self> {
        // SAFETY: the codec fixes the physical class and checked length.
        unsafe { RVector::from_storage(Self::Raw::produce(source, len, fill), len) }
    }
}

impl<T: RNativeType> Codec for T {
    type Raw = T::Storage;
    #[inline]
    fn encode(value: Self) -> Self::Raw {
        value.into_storage()
    }
    #[inline]
    fn decode(slot: Self::Raw) -> Result<Self, SexpError> {
        Ok(T::from_storage(slot))
    }
}

// Sealed. Only native physical slots select a class. Shape attachment
// requires fresh, unpublished ALTREP storage, never an alias of the input.
pub trait Physical: RNativeType + RVectorElement {
    /// # Safety
    /// Same rooting and access requirements as `Codec::mapped`.
    unsafe fn produce(source: SEXP, len: usize, fill: impl Fill<Self>) -> SEXP;
}

// Sidecar access uses TryFromSexp. The ordinary SEXP conversion forces an
// ALTREP buffer, whereas this internal slot is already typed by the map's
// constructor and rooted by the reader. Never return it to package code.
#[derive(Clone)]
pub(super) struct Source(pub(super) SEXP);

impl Source {
    // Terminal Rust reads already run inside call_r_callback. Keep the
    // ALTREP guard for genuine panics and R exits, but return provider
    // failures directly instead of turning them into R errors and back.
    // SAFETY: x is rooted and checked, start..start+len is in bounds and
    // dst is private, aligned storage for len physical slots, possibly uninit.
    pub(super) unsafe fn read_native<S: Physical>(
        &self,
        start: usize,
        dst: *mut S,
        len: usize,
    ) -> Option<Result<(), SexpError>> {
        let x = self.0;
        if !is_map(x) || !unsafe { x.altrep_data2_raw() }.is_nil() {
            return None;
        }
        crate::altrep_bridge::guarded_altrep_r_call(|| {
            let mut result = None;
            self.with_fill::<S>(|input, fill| {
                // Form a slice only after initializing every slot. On failure
                // the caller discards the entire destination, including gaps.
                for i in 0..len {
                    unsafe { dst.add(i).write(S::R_NA) };
                }
                let slots = unsafe { std::slice::from_raw_parts_mut(dst, len) };
                result = Some(fill.read(input, start, slots));
            });
            result
        })
    }

    // Rule out every other class and published buffers before entering the
    // two callback guards: an edit would pay for them again at each element.
    // SAFETY: the caller roots x. A callback can replace a wrapper's inner
    // vector, so keep that rooted independently throughout the visit.
    unsafe fn try_producer(x: SEXP, visit: &mut dyn FnMut(&Self)) -> Result<(), SexpError> {
        let inner = unsafe { super::unwrapped(x) };
        if is_map(inner) && unsafe { inner.altrep_data2_raw() }.is_nil() {
            let root = unsafe { OwnedProtect::new(inner) };
            let callback = std::cell::Cell::new(Some(visit));
            // Mirror the R accessor and ALTREP callback boundaries. Only
            // returned element errors are recoverable; never retry an R exit.
            unsafe {
                super::call_r_callback(|| {
                    crate::altrep_bridge::guarded_altrep_r_call(|| {
                        callback.take().unwrap()(&Self(root.get()));
                    })
                })?;
            }
        }
        Ok(())
    }
}

/// Read only selected atomic slots. Both destinations collect failures at
/// the original flat position, before any scalar R error gets formatted.
///
/// # Safety
/// `x` is rooted on R's thread, admitted as `S`, with `positions` in bounds.
/// `write` only decodes the copied value and writes private storage.
pub(crate) unsafe fn read_strided<S: RNativeType>(
    x: SEXP,
    mut positions: std::iter::StepBy<std::ops::Range<usize>>,
    write: &mut dyn FnMut(S) -> Result<(), SexpError>,
) -> Result<(), SexpError> {
    let mut errors = ElementErrors::default();
    // Resolve the producer once, not once per cell. If a reentrant read
    // publishes a buffer, resume via checked accessors at the next cell.
    unsafe {
        Source::try_producer(x, &mut |source| {
            source.with_fill::<S::Storage>(|input, fill| {
                while source.0.altrep_data2_raw().is_nil() {
                    let Some(i) = positions.next() else { break };
                    let mut value = [S::Storage::R_NA];
                    let mut valid = true;
                    fill.read_into(
                        input,
                        i,
                        &mut value,
                        &mut Report::Slots(&mut |_, e| {
                            valid = false;
                            errors.push(i, e);
                        }),
                    );
                    if valid && let Err(e) = write(S::from_storage(value[0])) {
                        errors.push(i, e);
                    }
                }
            });
        })?;
    }
    // Ordinary and foreign storage, including a published buffer. Never
    // fetch a gap: arbitrary providers may raise there or shorten in place.
    for i in positions {
        let index = isize::try_from(i).expect("index below XLENGTH");
        let value = if x.is_altrep() {
            unsafe { super::call_r_callback(|| (index < x.xlength()).then(|| S::elt(x, index)))? }
                .ok_or_else(|| SexpError::InvalidValue("vector shortened after admission".into()))?
        } else {
            S::elt(x, index)
        };
        if let Err(e) = write(value) {
            errors.push(i, e);
        }
    }
    errors.into_result((), "element")
}

// Only failed inputs need storage. In particular, do not infer validity
// from the slot: an NA may be a perfectly valid output of the producer.
#[derive(Default)]
pub(super) struct Rejected(pub(super) BTreeMap<usize, SexpError>);

impl Rejected {
    // A decoded Rust consumer spans multiple provider calls. Keep the failed
    // slots separate from the payload until the consumer has decoded the block.
    // SAFETY: as for Codec::fill. The caller roots x, never a borrowed buffer.
    pub(super) unsafe fn read<T: Codec>(
        x: SEXP,
        start: usize,
        dst: &mut [T::Raw],
    ) -> Result<Self, SexpError> {
        if let Some(failed) = unsafe { Self::try_producer(x, start, dst)? } {
            return Ok(failed);
        }
        // Ordinary vectors, published buffers and other classes retain their
        // checked region path, including malformed-provider diagnostics.
        unsafe { T::fill(x, start, dst)? };
        Ok(Self::default())
    }

    // Only the matching producer can return unformatted slot errors. Leave
    // fallback access to the caller: edits must use Elt, not Get_region.
    // SAFETY: as for read, with a matching physical slot type.
    pub(super) unsafe fn try_producer<S: RNativeType>(
        x: SEXP,
        start: usize,
        dst: &mut [S],
    ) -> Result<Option<Self>, SexpError> {
        let mut failed = Self::default();
        let mut filled = false;
        unsafe {
            Source::try_producer(x, &mut |source| {
                filled = failed.fill(source, start, dst);
            })?;
        }
        Ok(filled.then_some(failed))
    }

    fn record(&mut self, slot: usize, e: SexpError) {
        // A failed pair can report both sides for the same slot.
        match self.0.entry(slot) {
            Entry::Vacant(v) => {
                v.insert(e);
            }
            Entry::Occupied(mut v) => {
                *v.get_mut() = format!("{}; {e}", v.get()).into();
            }
        }
    }

    fn fill<S: RNativeType>(&mut self, source: &Source, start: usize, dst: &mut [S]) -> bool {
        let mut record = |slot, e| self.record(slot, e);
        let mut report = Report::Slots(&mut record);
        // Option<i32> admits both INTSXP and REALSXP. Normalize the former
        // to double slots here as in Codec::fill, without crossing back into
        // R and finalizing recoverable errors at the first failed block.
        if TypeId::of::<S>() == TypeId::of::<f64>() && source.0.type_of() == crate::SEXPTYPE::INTSXP
        {
            return source.with_fill::<i32>(|input, fill| {
                let mut raw = [i32::R_NA; BLOCK];
                for (j, out) in dst.chunks_mut(BLOCK).enumerate() {
                    let slots = &mut raw[..out.len()];
                    fill.read_into(input, start + j * BLOCK, slots, &mut report);
                    for (&n, result) in slots.iter().zip(out) {
                        *(result as &mut dyn Any).downcast_mut::<f64>().unwrap() = if n == i32::R_NA
                        {
                            f64::R_NA
                        } else {
                            f64::from(n)
                        };
                    }
                }
            });
        }
        source.with_fill(|input, fill| fill.read_into(input, start, dst, &mut report))
    }

    #[inline]
    pub(super) fn decode<T: Codec>(&mut self, i: usize, raw: T::Raw) -> Result<T, SexpError> {
        if self.0.is_empty() {
            return T::decode(raw);
        }
        match self.0.remove(&i) {
            Some(e) => Err(e),
            None => T::decode(raw),
        }
    }
}

impl Source {
    pub(super) fn with_scalar<T: MapElement>(&self, visit: &mut dyn FnMut(&Scalar<'_, T>)) -> bool {
        // A later map can ask R for a writable pointer to this intermediate.
        // Take an owned handle, not a borrow that would block that edit.
        // SAFETY: the enclosing map roots self. Root its input independently
        // while the owner is borrowed, before any callback can replace it.
        let Some(Some(guard)) = (unsafe {
            with_map(self.0, |input, producer| {
                let fill = producer.downcast_ref::<Rc<dyn Fill<T::Raw>>>()?;
                Some((super::RObject::root(input), Rc::clone(fill)))
            })
        }) else {
            return false;
        };
        let step = NestedRead::enter();
        crate::altrep_data::with_data_borrow((guard, step), |((input, fill), _)| {
            let x = input.as_sexp();
            let mut decode = |read: &Scalar<'_, T::Raw>| {
                visit(&|i| {
                    // A previous callback can publish and edit this intermediate.
                    if unsafe { self.0.altrep_data2_raw() }.is_nil() {
                        read(i).and_then(T::decode)
                    } else {
                        self.try_one(i)
                    }
                });
            };
            if !fill.with_scalar(x, &mut decode) {
                // The innermost step may be any producer, including a zip
                // with two failures at one slot. Keep its usual diagnostics.
                decode(&|i| {
                    let mut raw = [T::Raw::R_NA];
                    let mut rejected = Rejected::default();
                    fill.read_into(
                        x,
                        i,
                        &mut raw,
                        &mut Report::Slots(&mut |j, e| rejected.record(j, e)),
                    );
                    rejected.0.remove(&i).map_or(Ok(raw[0]), Err)
                });
            }
        });
        true
    }

    pub(super) fn try_one<T: MapElement>(&self, i: usize) -> Result<T, SexpError> {
        // A type-changing scalar read needs only one physical input slot.
        // Keep the R encoding boundary (including NA) even on the direct path.
        let mut raw = T::Raw::R_NA;
        let mut rejected = Rejected::default();
        if rejected.fill(self, i, std::slice::from_mut(&mut raw)) {
            return rejected.decode::<T>(i, raw);
        }
        let x = self.0;
        let read = || {
            assert!(i < x.len(), "vector shortened after admission");
            // SAFETY: the source is checked at admission and rooted by the reader.
            unsafe { T::read(x, isize::try_from(i).expect("index below XLENGTH"), false) }
        };
        if x.is_altrep() {
            // SAFETY: the reader roots x; the callback holds no Rust resources.
            unsafe { crate::unwind_protect::call_r_callback(read) }
                .unwrap_or_else(|e| panic!("{e}"))
        } else {
            read()
        }
    }

    // Resolve the producer on each read. A writable pointer obtained even
    // *after* composition makes that layer's R buffer authoritative. Never
    // assume matching SEXPTYPE implies a compatible Rust slot (newtypes).
    pub(super) fn with_fill<S: RNativeType>(&self, visit: impl FnOnce(SEXP, &dyn Fill<S>)) -> bool {
        // SAFETY: the enclosing reader roots the intermediate and the call
        // stays inside its checked borrow, including reentrant callbacks.
        unsafe {
            with_map(self.0, |source, producer| {
                let Some(fill) = producer.downcast_ref::<Rc<dyn Fill<S>>>() else {
                    return false;
                };
                visit(source, fill.as_ref());
                true
            })
        }
        .unwrap_or(false)
    }

    fn read_region<T: MapElement>(&self, start: usize, dst: &mut [T::Raw]) -> Rejected {
        let mut rejected = Rejected::default();
        if !rejected.fill(self, start, dst) {
            // SAFETY: the owner roots and types the source. Read only the
            // requested range and never borrow R storage across user code.
            unsafe { T::fill(self.0, start, dst) }.unwrap_or_else(|e| panic!("{e}"));
        }
        rejected
    }

    // Unary transforms and the varying side of broadcasts use the same
    // in-place producer path. The visitor owns error reporting for both.
    pub(super) fn visit<T: MapElement, S: RNativeType>(
        &self,
        start: usize,
        dst: &mut [S],
        mut visit: impl FnMut(usize, Result<T, SexpError>, &mut S),
    ) {
        // A matching producer writes the exact intermediate R slots straight
        // into our destination. Decode them in place: a native NA, e.g., must
        // become None when the next map reads it as an optional element.
        let same = TypeId::of::<T::Raw>() == TypeId::of::<S>();
        let mut rejected = Rejected::default();
        if dst.len() == 1 {
            visit(start, self.try_one(start), &mut dst[0]);
        } else if same && rejected.fill(self, start, dst) {
            for (i, slot) in dst.iter_mut().enumerate() {
                // Monomorphization folds the exact-type check. No bit casts
                // between same-sized but differently interpreted R types.
                let raw = *(&*slot as &dyn Any).downcast_ref::<T::Raw>().unwrap();
                visit(start + i, rejected.decode::<T>(start + i, raw), slot);
            }
        } else {
            let mut raw = [T::Raw::R_NA; BLOCK];
            for (chunk, out) in dst.chunks_mut(BLOCK).enumerate() {
                let offset = chunk * BLOCK;
                let input = &mut raw[..out.len()];
                // Matching slots already tried the producer above. A type
                // change can still fill a bounded input block directly.
                if same {
                    // SAFETY: rooted, admitted source; private bounded block.
                    unsafe { T::fill(self.0, start + offset, input) }
                        .unwrap_or_else(|e| panic!("{e}"));
                } else {
                    rejected = self.read_region::<T>(start + offset, input);
                }
                for (i, (&value, slot)) in input.iter().zip(out).enumerate() {
                    visit(
                        start + offset + i,
                        rejected.decode::<T>(start + offset + i, value),
                        slot,
                    );
                }
            }
        }
    }
}

impl IntoR for Source {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.0)
    }
}

impl crate::TryFromSexp for Source {
    type Error = std::convert::Infallible;
    crate::owned_sexp!();
    fn try_from_sexp(x: SEXP) -> Result<Self, Self::Error> {
        Ok(Self(x))
    }
}

// Output slot and original diagnostic position coincide except through a
// gather. Consumers decode by slot; a terminal read reports the original.
pub enum Report<'a> {
    Batch(&'a mut dyn FnMut(usize, SexpError)),
    Slots(&'a mut dyn FnMut(usize, SexpError)),
}

impl Report<'_> {
    pub(crate) fn push(&mut self, i: usize, e: SexpError) {
        match self {
            Self::Batch(emit) | Self::Slots(emit) => emit(i, e),
        }
    }
}

pub(super) type Scalar<'a, S> = dyn Fn(usize) -> Result<S, SexpError> + 'a;

// Keep the concrete producer behind the same Rc as a closure. A selection
// can recognize another Gather without an extra allocation or side table.
pub trait Fill<S>: Any {
    // A gather can split a single request into many runs, including scalar
    // reads. Report failures in producer coordinates without committing any
    // part of the destination. Only read() may hand values to a consumer.
    fn read_into(&self, source: SEXP, start: usize, dst: &mut [S], report: &mut Report<'_>);

    // Return true only if the visitor ran with a prepared chain of maps.
    fn with_scalar(&self, _source: SEXP, _visit: &mut dyn FnMut(&Scalar<'_, S>)) -> bool {
        false
    }

    fn read(&self, source: SEXP, start: usize, dst: &mut [S]) -> Result<(), SexpError> {
        let mut errors = ElementErrors::default();
        self.read_into(
            source,
            start,
            dst,
            &mut Report::Batch(&mut |i, e| errors.push(i, e)),
        );
        errors.into_result((), "element")
    }
}

impl<S, F: Fn(SEXP, usize, &mut [S], &mut Report<'_>) + 'static> Fill<S> for F {
    fn read_into(&self, source: SEXP, start: usize, dst: &mut [S], report: &mut Report<'_>) {
        self(source, start, dst, report);
    }
}

thread_local! {
    /// Stack address of the outermost running [`NestedRead`], or 0.
    static OUTERMOST_READ: Cell<usize> = const { Cell::new(0) };
}

/// One lazy step reading the step below it. Each step uses more of the C
/// stack (about 4 KiB), and running out of that ends the R session, so a
/// vector of about a thousand steps is refused with an error instead.
struct NestedRead {
    previous: usize,
}

impl NestedRead {
    /// Half of the usual 8 MiB. R and the package's own code need the rest.
    const STACK: usize = 4 << 20;

    #[inline]
    fn enter() -> Self {
        let here = 0_u8;
        let here = std::ptr::from_ref(std::hint::black_box(&here)).addr();
        let previous = OUTERMOST_READ.get();
        // The stack grows down. An address above the recorded one belongs to
        // a new read: an R error can jump past the drop that clears it.
        if previous <= here {
            OUTERMOST_READ.set(here);
        } else {
            assert!(
                previous - here < Self::STACK,
                "too many lazy steps (`map`, `zip_map`, `chain`) on top of each other to read \
                 this vector: copy it with `try_copy_to_r` every few hundred steps"
            );
        }
        Self { previous }
    }
}

impl Drop for NestedRead {
    fn drop(&mut self) {
        OUTERMOST_READ.set(self.previous);
    }
}

macro_rules! mapped {
    ($($class:ident, $reader:ident, $derive:ident, $data:ident, $out:ty, $elt:ty, $slot:ty;)+) => {
        // The class check of with_map, without entering the class's reader.
        fn is_map(x: SEXP) -> bool {
            x.is_altrep()
                && ($(
                    x.type_of() == <$out as RNativeType>::SEXP_TYPE
                        && unsafe { $class::get_or_init_class().inherits(x) }
                )||+)
        }

        // A map reads its source only until it has a cache. Borrow preflight
        // and fused evaluation must follow exactly the same edges.
        // SAFETY: the caller roots x throughout the visit and while using
        // any returned sidecar. Never retain a reference to the producer.
        pub(crate) unsafe fn with_map<R>(x: SEXP, visit: impl FnOnce(SEXP, &dyn Any) -> R) -> Option<R> {
            if !x.is_altrep() { return None; }
            $(
                if x.type_of() == <$out as RNativeType>::SEXP_TYPE
                    && unsafe { $class::get_or_init_class().inherits(x) }
                    && unsafe { x.altrep_data2_raw_unchecked() }.is_nil()
                {
                    let _step = NestedRead::enter();
                    // SAFETY: class identity establishes the private owner
                    // type. Rooting it can run finalizers; recheck the cache.
                    return unsafe { $class::with_reader(x, |view| {
                        if !x.altrep_data2_raw_unchecked().is_nil() { return None; }
                        Some(visit($class::source(&view.owner).0, &view.owner.fill))
                    }) };
                }
            )+
            None
        }
        $(
        #[derive(Clone, miniextendr_macros::$derive)]
        #[altrep(reader = $reader, duplicate = "clone")]
        struct $class {
            #[r_data(ref)]
            source: Sidecar<Source>,
            len: usize,
            fill: Rc<dyn Fill<$out>>,
        }

        impl AltrepLen for $reader<'_> {
            fn altrep_len(&self) -> usize {
                self.owner.len
            }
        }

        impl $data for $reader<'_> {
            fn elt(&self, i: usize) -> $elt {
                let mut value = [<$out as RNativeType>::R_NA];
                self.owner.fill.read($class::source(&self.owner).0, i, &mut value).unwrap_or_else(|e| crate::unwind_protect::return_altrep_error(crate::condition::plain_err_parts(e.to_string())));
                <$elt>::from(value[0])
            }
            fn get_region(&self, start: usize, len: usize, buf: &mut [$slot]) -> usize {
                let n = len.min(buf.len()).min(self.owner.len.saturating_sub(start));
                if n != 0 {
                    // The logical ABI takes i32, while map slots use its
                    // repr(transparent) RLogical wrapper (all bits valid).
                    // All other families use identical types on both sides.
                    let slots = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr().cast::<$out>(), n) };
                    self.owner.fill.read($class::source(&self.owner).0, start, slots).unwrap_or_else(|e| crate::unwind_protect::return_altrep_error(crate::condition::plain_err_parts(e.to_string())));
                }
                n
            }
        }

        impl Physical for $out {
            unsafe fn produce(source: SEXP, len: usize, fill: impl Fill<Self>) -> SEXP {
                let mapped = $class {
                    source: Sidecar::new(Source(source)),
                    len,
                    fill: Rc::new(fill),
                };
                mapped.into_sexp()
            }
        }
        )+
    };
}

mapped! {
    MappedInteger, IntegerReader, AltrepInteger, AltIntegerData, i32, i32, i32;
    MappedReal, RealReader, AltrepReal, AltRealData, f64, f64, f64;
    MappedRaw, RawReader, AltrepRaw, AltRawData, u8, u8, u8;
    MappedComplex, ComplexReader, AltrepComplex, AltComplexData, Rcomplex, Rcomplex, Rcomplex;
    MappedLogical, LogicalReader, AltrepLogical, AltLogicalData, RLogical, Logical, i32;
}
