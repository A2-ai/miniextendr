//! Preparing an argument whose native borrow depends on the arm its
//! conversion takes (#1504).
//!
//! An `Either` borrows through whichever arm converts first, and only the
//! conversion can tell which. A generated wrapper's alias check first takes
//! both arms ([`NativeBorrow::either`]); when that union meets another
//! argument, the wrapper prepares the argument
//! ([`TryFromSexp::__mx_prepare`]): the conversion runs once, up to the point
//! where it would build a native reference. An owned arm's value is kept, so
//! it converts once. A borrowing arm records what it borrows and the arms
//! that lead to it, and builds its reference only after the check passes
//! ([`TryFromSexp::__mx_materialize`], through [`convert`]).
//!
//! A container (#2340) prepares each element independently. [`Elements`]
//! gathers the rooted inputs that will be borrowed, in position order. A
//! closure retains each element's typed preparation, including owned values,
//! until the guard has checked those inputs. The plain vector and top-level
//! `Either` paths need neither the closure nor the list.

use crate::from_r::{NativeBorrow, SexpError, TryFromSexp};
use crate::{Root, SEXP, TryFromRoot};

/// The arms a prepared conversion took through nested `Either`s, outermost
/// first: bit `k` is the arm at depth `k` (set for the right arm).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arms {
    bits: u64,
    depth: u32,
}

impl Arms {
    /// No `Either` above the borrowing leaf.
    pub const LEAF: Self = Self { bits: 0, depth: 0 };

    /// This path under one more `Either` whose arm is the right one when
    /// `right`. `None` past 64 levels, which the caller treats as undecided.
    pub const fn under(self, right: bool) -> Option<Self> {
        if self.depth == u64::BITS {
            return None;
        }
        Some(Self {
            bits: (self.bits << 1) | if right { 1 } else { 0 },
            depth: self.depth + 1,
        })
    }

    /// Whether the outermost arm is the right one, and the path below it.
    pub const fn pop(self) -> (bool, Self) {
        (
            self.bits & 1 == 1,
            Self {
                bits: self.bits >> 1,
                depth: self.depth.saturating_sub(1),
            },
        )
    }
}

/// An argument's conversion as a generated wrapper's alias check leaves it:
/// `T`'s, whose conversion error is `E`.
///
/// The type has no `TryFromSexp` bound, so a wrapper can declare and read
/// the state of an argument whose type has no conversion without a second
/// error: [`convert`] reports it, at the type.
#[doc(hidden)]
#[must_use]
pub enum Prepared<'call, T, E = <T as TryFromSexp>::Error> {
    /// Not prepared: it converts after the check, which takes its declared
    /// metadata.
    Unprepared,
    /// Converted during preparation and borrows nothing native: the value
    /// is the argument.
    Ready(T),
    /// Failed during preparation. The error is reported where the argument
    /// converts, so the order of argument errors does not change.
    Failed(E),
    /// A borrowing arm will convert: `borrow` is all it borrows, `arms` the
    /// way to it. Its reference is built after the check.
    Deferred {
        /// What the selected arm borrows.
        borrow: Option<NativeBorrow>,
        /// The arms from the argument's type down to the borrowing leaf.
        arms: Arms,
    },
    /// A container with borrowing elements. Each element keeps its own
    /// preparation until the second pass has checked the selected inputs.
    Container(Container<'call, T, E>),
    /// The arm could not be learned without building a reference: it
    /// converts after the check, which takes `borrow` (every arm it may
    /// still take).
    Undecided(Option<NativeBorrow>),
}

/// Keep the materializer inseparable from the inputs it will borrow.
/// Only this crate may invoke it, after checking those inputs.
#[doc(hidden)]
pub struct Container<'call, T, E> {
    pub(crate) elements: Elements<'call>,
    pub(crate) finish: Box<dyn FnOnce() -> Result<T, E> + 'call>,
}

impl<T: TryFromSexp> Prepared<'_, T> {
    /// A borrowing leaf whose checks passed: its conversion will succeed and
    /// borrow what `T::NATIVE_BORROW` says.
    pub fn deferred() -> Self {
        Self::Deferred {
            borrow: T::NATIVE_BORROW,
            arms: Arms::LEAF,
        }
    }
}

impl<'call, T, E> Prepared<'call, T, E> {
    /// An owned conversion's result.
    pub fn from_result(result: Result<T, E>) -> Self {
        match result {
            Ok(value) => Self::Ready(value),
            Err(error) => Self::Failed(error),
        }
    }

    /// What the argument borrows for the second pass of the check, given its
    /// declared metadata.
    pub fn borrow(&self, declared: Option<NativeBorrow>) -> Option<NativeBorrow> {
        match self {
            Self::Unprepared | Self::Container(_) => declared,
            Self::Ready(_) | Self::Failed(_) => None,
            Self::Deferred { borrow, .. } | Self::Undecided(borrow) => *borrow,
        }
    }

    /// When present, visit these rooted inputs instead of walking the
    /// container's declared shape. Each position represents one conversion.
    pub fn selected(&self) -> Option<&[Input<'call>]> {
        match self {
            Self::Container(container) => Some(&container.elements.inputs),
            _ => None,
        }
    }

    /// Update one slot for the joint second pass. Keep the arm metadata
    /// and the retained children from the same preparation together.
    #[doc(hidden)]
    #[inline]
    pub fn record<'a>(
        &'a self,
        borrow: &mut Option<NativeBorrow>,
        inputs: &mut Option<&'a [Input<'call>]>,
    ) {
        *borrow = self.borrow(*borrow);
        *inputs = self.selected();
    }

    /// Second pass for the sole input marked by [`super::borrow::select_one`].
    /// Keep the checked inputs and the conversion that will use them together.
    ///
    /// # Safety
    ///
    /// As for [`super::borrow::assert_prepared`]. This must be the preparation
    /// of `arg` and the only native input. Keep the scope alive through the call.
    #[doc(hidden)]
    #[inline]
    pub unsafe fn assert_one(&self, arg: (SEXP, &str), declared: Option<NativeBorrow>) {
        unsafe {
            super::borrow::assert_prepared([arg], [self.borrow(declared)], [self.selected()])
        };
    }

    /// The preparation of a type that wraps `T`: `value` and `error` build
    /// its value and error, and its `__mx_materialize` must follow the same
    /// arms through `T`'s.
    pub fn map<U: TryFromSexp>(
        self,
        value: impl FnOnce(T) -> U + 'call,
        error: impl FnOnce(E) -> U::Error + 'call,
    ) -> Prepared<'call, U>
    where
        T: 'call,
        E: 'call,
    {
        match self {
            Self::Unprepared => Prepared::Unprepared,
            Self::Ready(v) => Prepared::Ready(value(v)),
            Self::Failed(e) => Prepared::Failed(error(e)),
            Self::Container(Container { elements, finish }) => Prepared::Container(Container {
                elements,
                finish: Box::new(move || finish().map(value).map_err(error)),
            }),
            Self::Deferred { borrow, arms } => Prepared::Deferred { borrow, arms },
            Self::Undecided(borrow) => Prepared::Undecided(borrow),
        }
    }

    /// This preparation as one arm of an `Either` (`right` for the right
    /// arm), whose own metadata is `either`.
    pub fn arm<U: TryFromSexp>(
        self,
        right: bool,
        value: impl FnOnce(T) -> U,
        either: Option<NativeBorrow>,
    ) -> Prepared<'call, U> {
        match self {
            Self::Ready(v) => Prepared::Ready(value(v)),
            Self::Deferred { borrow, arms } => match arms.under(right) {
                Some(arms) => Prepared::Deferred { borrow, arms },
                None => Prepared::Undecided(either),
            },
            Self::Undecided(borrow) => Prepared::Undecided(borrow),
            Self::Unprepared | Self::Failed(_) | Self::Container(_) => {
                unreachable!("only a ready or deferred arm records a path")
            }
        }
    }
}

/// Convert an argument that a generated wrapper's alias check may have
/// prepared. A deferred arm builds its reference here.
///
/// # Safety
///
/// Use the original argument on R's main thread. Keep it and the preparation
/// roots live through the last use of every resulting borrow. Check this
/// preparation's inputs against one another and all competing borrows before
/// conversion, and preserve exclusive access to mutable storage throughout.
///
/// ```compile_fail,E0133
/// use miniextendr_api::{SEXP, from_r::prepared::{Prepared, convert}};
/// fn bypass(input: SEXP) {
///     let _ = convert::<Vec<&mut i32>>(Prepared::Unprepared, input);
/// }
/// ```
#[doc(hidden)]
#[inline]
pub unsafe fn convert<T: TryFromSexp>(
    prepared: Prepared<'_, T>,
    sexp: SEXP,
) -> Result<T, T::Error> {
    match prepared {
        Prepared::Unprepared | Prepared::Undecided(_) => unsafe { T::__mx_read(sexp) },
        Prepared::Ready(value) => Ok(value),
        Prepared::Container(container) => (container.finish)(),
        Prepared::Failed(error) => Err(error),
        Prepared::Deferred { arms, .. } => unsafe { T::__mx_materialize(sexp, arms) },
    }
}

/// Retain a shared list's original children for both preflight and its
/// lifetime-bound conversion. A `Root` alone never grants mutable access.
#[doc(hidden)]
pub fn retain<'a, T: TryFromRoot<'a> + 'a>(input: Root<'a>) -> Prepared<'a, T, T::Error> {
    let mut elements = Elements::default();
    let finish = Box::new(T::__mx_retain(input, &mut elements));
    Prepared::Container(Container { elements, finish })
}

/// A rooted conversion can either use its retained inputs or start with
/// the original call root, as it does for an ordinary list.
///
/// # Safety
///
/// As for [`convert`]. The preparation must be the one returned by [`retain`]
/// for this root, or [`Prepared::Unprepared`] for an unselected argument.
#[doc(hidden)]
pub unsafe fn convert_rooted<'a, T: TryFromRoot<'a>>(
    prepared: Prepared<'_, T, T::Error>,
    input: Root<'a>,
) -> Result<T, T::Error> {
    match prepared {
        Prepared::Container(container) => (container.finish)(),
        Prepared::Unprepared => T::try_from_root(input),
        _ => unreachable!("a rooted argument only retains children"),
    }
}

/// The preparation of a native reference conversion whose checks `check`
/// runs: a passed check defers the reference, a failed one is the error.
pub(crate) fn native_leaf<'call, T: TryFromSexp>(
    check: Result<(), T::Error>,
) -> Prepared<'call, T> {
    match check {
        Ok(()) => Prepared::deferred(),
        Err(error) => Prepared::Failed(error),
    }
}

/// Optional containers read NULL before preparing their elements.
pub(crate) fn optional<'call, T>(root: Root<'call>) -> Prepared<'call, Option<T>>
where
    T: TryFromSexp + 'call,
    T::Error: Into<SexpError>,
    Option<T>: TryFromSexp<Error = SexpError>,
{
    if root.get().is_nil() {
        Prepared::Ready(None)
    } else {
        unsafe { T::__mx_prepare(root) }.map(Some, Into::into)
    }
}

/// A list whose elements each convert from an R object. Retain their
/// positions for both the alias check and any batched conversion errors.
pub(crate) fn rows<'call, T>(root: Root<'call>, position: &'static str) -> Prepared<'call, Vec<T>>
where
    T: TryFromSexp + 'call,
    T::Error: Into<SexpError>,
    Vec<T>: TryFromSexp<Error = SexpError>,
{
    let mut elements = Elements::default();
    let rows = super::map_vecsxp_with(root.get(), |_, elem| Ok(elements.read::<T>(root, elem)));
    let rows = match rows {
        Err(e) => return Prepared::Failed(e),
        Ok(rows) => rows,
    };
    if !elements.undecided && rows.iter().any(Result::is_err) {
        return failures(rows.into_iter().map(Result::err), position);
    }
    elements.build(move || {
        let mut values = Vec::with_capacity(rows.len());
        let mut errors = super::ElementErrors::default();
        for (index, row) in rows.into_iter().enumerate() {
            match row.and_then(Element::finish) {
                Ok(value) => values.push(value),
                Err(error) => errors.push(index, error),
            }
        }
        errors.into_result(values, position)
    })
}

/// A container with a known failure and no undecided siblings will never
/// borrow. Batch all its errors now. With undecided siblings, finish the
/// whole batch after the alias check so their failures count as well.
pub(crate) fn failures<'call, T: TryFromSexp<Error = SexpError>>(
    fields: impl IntoIterator<Item = Option<SexpError>>,
    position: &str,
) -> Prepared<'call, T> {
    let mut errors = super::ElementErrors::default();
    for (index, error) in fields.into_iter().enumerate() {
        if let Some(error) = error {
            errors.push(index, error);
        }
    }
    let error = errors.into_result((), position);
    Prepared::Failed(error.expect_err("called only with a failed field"))
}

/// One checked input of a prepared container.
#[doc(hidden)]
pub struct Input<'call> {
    /// The exact object that conversion will use.
    pub root: Root<'call>,
    pub(super) borrow: NativeBorrow,
    // A fallback excludes its left arm's preceding inputs. A relative
    // count survives appending this container to its parent's list.
    pub(super) excludes_previous: usize,
}

/// Native inputs selected by a container. A single position can itself
/// describe an undecided conversion with multiple possible borrows.
#[doc(hidden)]
#[derive(Default)]
pub struct Elements<'call> {
    inputs: Vec<Input<'call>>,
    pub(crate) undecided: bool,
}

/// An element's input and its typed conversion, consumed together.
pub(crate) struct Element<'call, T: TryFromSexp> {
    input: Root<'call>,
    prepared: Prepared<'call, T>,
}

impl<T: TryFromSexp> Element<'_, T>
where
    T::Error: Into<SexpError>,
{
    pub(crate) fn finish(self) -> Result<T, SexpError> {
        // SAFETY: the enclosing container retains this input and checks
        // all of its borrows before invoking the materializer.
        unsafe { convert(self.prepared, self.input.get()) }.map_err(Into::into)
    }
}

impl<'call> Elements<'call> {
    pub(crate) fn retain(&mut self, root: Root<'call>, borrow: Option<NativeBorrow>) {
        if let Some(borrow) = borrow {
            self.inputs.push(Input {
                root,
                borrow,
                excludes_previous: 0,
            });
        }
    }

    /// An outer Either still has both choices when a borrowing field of
    /// its left container needs the actual conversion to decide.
    #[cfg(feature = "either")]
    pub(crate) fn include_fallback(&mut self, root: Root<'call>, borrow: Option<NativeBorrow>) {
        if let Some(borrow) = borrow {
            self.inputs.push(Input {
                root,
                borrow,
                excludes_previous: self.inputs.len(),
            });
        }
    }

    pub(crate) fn read<T: TryFromSexp + 'call>(
        &mut self,
        parent: Root<'call>,
        child: SEXP,
    ) -> Result<Element<'call, T>, SexpError>
    where
        T::Error: Into<SexpError>,
    {
        // An ALTREP list can return a fresh child on each access. Check and
        // convert this exact one. Ordinary lists already root their elements.
        let input = unsafe { parent.protect_child(child) };
        let mut prepared = unsafe { T::__mx_prepare(input) };
        match prepared {
            Prepared::Failed(error) => return Err(error.into()),
            Prepared::Container(Container {
                ref mut elements, ..
            }) => {
                self.inputs.append(&mut elements.inputs);
                self.undecided |= elements.undecided;
            }
            _ => {
                self.undecided |= matches!(prepared, Prepared::Unprepared | Prepared::Undecided(_));
                self.retain(input, prepared.borrow(T::NATIVE_BORROW));
            }
        }
        Ok(Element { input, prepared })
    }

    /// Maps stop at their first error. A previously read value can still
    /// fail during conversion, so finish the prefix before reporting a
    /// later preparation error. Never read past that error.
    pub(crate) fn sequence<T: TryFromSexp<Error = SexpError>>(
        self,
        status: Result<(), SexpError>,
        finish: impl FnOnce() -> Result<T, SexpError> + 'call,
    ) -> Prepared<'call, T> {
        match status {
            Err(error) if !self.undecided => Prepared::Failed(error),
            _ => self.build(move || {
                let value = finish()?;
                status.map(|()| value)
            }),
        }
    }

    /// All elements have prepared. An entirely owned container can finish
    /// now, so it leaves no inputs for the second pass.
    pub(crate) fn build<T: TryFromSexp>(
        self,
        finish: impl FnOnce() -> Result<T, T::Error> + 'call,
    ) -> Prepared<'call, T> {
        if self.inputs.is_empty() && !self.undecided {
            Prepared::from_result(finish())
        } else {
            Prepared::Container(Container {
                elements: self,
                finish: Box::new(finish),
            })
        }
    }
}

#[cfg(test)]
mod tests;
