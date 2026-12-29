//! Native vector borrow metadata and pre-conversion alias checks.

use super::prepared::Input;
use crate::{R_xlen_t, RLogical, RNativeType, Rcomplex, SEXP, SEXPTYPE, SexpExt};

/// A container's prepared borrows in element order. Each input is the one
/// its conversion will use, even for an uncached ALTREP list element.
type Selected<'a> = Option<&'a [Input<'a>]>;

/// Byte addresses used only for overlap checks. Conversions retain their
/// original typed pointers for creating references after preflight.
#[derive(Clone, Copy)]
pub(super) struct BufferRange {
    start: usize,
    bytes: usize,
}

impl BufferRange {
    pub(super) fn new<T>(data: *const T, len: usize) -> Self {
        Self {
            start: data.addr(),
            bytes: len * size_of::<T>(),
        }
    }

    pub(super) fn overlaps(self, other: Self) -> bool {
        if self.bytes == 0 || other.bytes == 0 {
            return false;
        }
        if self.start <= other.start {
            other.start - self.start < self.bytes
        } else {
            self.start - other.start < other.bytes
        }
    }

    unsafe fn of_vector<T: RNativeType>(sexp: SEXP, mutable: bool) -> Self {
        let data = if mutable {
            unsafe { T::dataptr_mut(sexp).cast_const() }
        } else {
            unsafe { crate::sys::DATAPTR_RO(sexp).cast::<T>() }
        };
        Self::new(data, sexp.len())
    }

    /// The buffer `sexp` exposes without building one. Empty if there is none.
    unsafe fn exposed<T: RNativeType>(sexp: SEXP) -> Self {
        let len = sexp.len();
        let data = unsafe { T::dataptr_or_null(sexp) };
        Self::new(data, if data.is_null() { 0 } else { len })
    }
}

/// The native vector storage borrowed by a conversion.
///
/// Homogeneous containers add list levels; tuples describe each positional
/// field separately. Optional NULLs require no extra level. Owned fields have
/// no descriptor and never participate in alias checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeBorrow {
    shape: BorrowShape,
    list_depth: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BorrowShape {
    Vector {
        sexptype: SEXPTYPE,
        mutable: bool,
        scalar: bool,
    },
    /// A rooted handle ([`RVector`](crate::RVector), [`RObject`](crate::RObject))
    /// holding no pointer. It reads the vector, or anything in the list,
    /// while the call's other borrows are live.
    Lazy,
    Tuple(&'static [Option<NativeBorrow>]),
    /// The arms of an `Either`, left first. Which arm borrows depends on which
    /// conversion succeeds, so the walk takes both (#1504).
    Either(&'static [Option<NativeBorrow>; 2]),
    /// A `match_arg` / `choices` `Either<T, R>`: character or factor input is
    /// the owned choice, any other input converts to `R`. The input's type
    /// alone decides it.
    ChoiceOr(&'static Option<NativeBorrow>),
}

impl NativeBorrow {
    /// A reference to the only element of a native R vector.
    pub const fn scalar(sexptype: SEXPTYPE, mutable: bool) -> Self {
        Self {
            shape: BorrowShape::Vector {
                sexptype,
                mutable,
                scalar: true,
            },
            list_depth: 0,
        }
    }

    /// A slice over a native R vector, with empty vectors excluded from conflicts.
    pub const fn slice(sexptype: SEXPTYPE, mutable: bool) -> Self {
        Self {
            shape: BorrowShape::Vector {
                sexptype,
                mutable,
                scalar: false,
            },
            list_depth: 0,
        }
    }

    /// A handle that reads its vector, or a list and everything in it, during
    /// the call. It conflicts with a mutable borrow of the same storage. The
    /// check never makes a lazy vector build a contiguous copy.
    pub const fn lazy() -> Self {
        Self {
            shape: BorrowShape::Lazy,
            list_depth: 0,
        }
    }

    /// Borrow metadata for a positional R list with exactly this many fields.
    /// Returns `None` when every field is owned.
    pub const fn tuple(fields: &'static [Option<Self>]) -> Option<Self> {
        let mut index = 0;
        while index < fields.len() {
            if fields[index].is_some() {
                return Some(Self {
                    shape: BorrowShape::Tuple(fields),
                    list_depth: 0,
                });
            }
            index += 1;
        }
        None
    }

    /// Borrow metadata for an `Either` whose arms convert with `arms`, left
    /// first. Returns `None` when neither arm borrows.
    ///
    /// The check treats it as the union of the arms, which is sound without
    /// knowing which arm converts. When that union meets another argument, a
    /// generated wrapper prepares the argument
    /// ([`TryFromSexp::__mx_prepare`](crate::from_r::TryFromSexp)) to learn
    /// the arm its conversion takes, and checks that arm alone.
    pub const fn either(arms: &'static [Option<Self>; 2]) -> Option<Self> {
        if arms[0].is_none() && arms[1].is_none() {
            None
        } else {
            Some(Self {
                shape: BorrowShape::Either(arms),
                list_depth: 0,
            })
        }
    }

    /// Borrow metadata for a `match_arg` / `choices` parameter of type
    /// `Either<T, R>`, where `right` is `R`'s: character or factor input goes
    /// to the owned choice `T`, any other input to `R`. Returns `None` when
    /// `R` borrows nothing.
    #[expect(
        clippy::ref_option,
        reason = "BorrowShape::ChoiceOr stores this &'static reference"
    )]
    pub const fn choice_or(right: &'static Option<Self>) -> Option<Self> {
        if right.is_none() {
            None
        } else {
            Some(Self {
                shape: BorrowShape::ChoiceOr(right),
                list_depth: 0,
            })
        }
    }

    /// Whether any conversion here may need to select an `Either` arm.
    pub const fn selects(borrow: Option<Self>) -> bool {
        let Some(borrow) = borrow else { return false };
        match borrow.shape {
            BorrowShape::Either(_) => true,
            BorrowShape::Tuple(fields) => {
                let mut i = 0;
                while i < fields.len() {
                    if Self::selects(fields[i]) {
                        return true;
                    }
                    i += 1;
                }
                false
            }
            BorrowShape::Vector { .. } | BorrowShape::Lazy | BorrowShape::ChoiceOr(_) => false,
        }
    }

    /// Can this conversion borrow an element of an R list? A list may
    /// produce a fresh, uncached object at every access, even if its only
    /// borrowed element is shared and the call needs no alias check.
    pub const fn reads_list(borrow: Option<Self>) -> bool {
        let Some(borrow) = borrow else { return false };
        borrow.list_depth > 0
            || match borrow.shape {
                BorrowShape::Tuple(_) => true,
                BorrowShape::Either(arms) => Self::reads_list(arms[0]) || Self::reads_list(arms[1]),
                BorrowShape::ChoiceOr(right) => Self::reads_list(*right),
                // A handle roots each element it reads.
                BorrowShape::Vector { .. } | BorrowShape::Lazy => false,
            }
    }

    /// The two reasons to prepare: learn an arm, or retain transient children.
    pub const fn may_prepare(borrow: Option<Self>) -> bool {
        Self::selects(borrow) || Self::reads_list(borrow)
    }

    /// Forward an element conversion through one R list level.
    pub const fn in_list(borrow: Option<Self>) -> Option<Self> {
        match borrow {
            Some(mut borrow) => {
                borrow.list_depth += 1;
                Some(borrow)
            }
            None => None,
        }
    }

    /// The metadata this shape is made of: a tuple's fields, the arms of an
    /// `Either`, a choice `Either`'s other arm. Empty for a leaf.
    fn parts(self) -> &'static [Option<Self>] {
        match self.shape {
            BorrowShape::Vector { .. } | BorrowShape::Lazy => &[],
            BorrowShape::Tuple(fields) => fields,
            BorrowShape::Either(arms) => arms,
            BorrowShape::ChoiceOr(right) => core::slice::from_ref(right),
        }
    }

    /// Whether the check of this metadata takes both arms of an `Either`
    /// anywhere in it.
    fn has_either(self) -> bool {
        matches!(self.shape, BorrowShape::Either(_))
            || self.parts().iter().flatten().any(|part| part.has_either())
    }

    /// Whether this and `other` can borrow one R vector, one of them
    /// mutably. Two vectors, the common pair, are compared here; a shape
    /// made of parts goes to the out-of-line [`Self::parts_conflict_with`].
    #[inline]
    fn conflicts_with(self, other: Self) -> bool {
        if let (BorrowShape::Vector { mutable: am, .. }, BorrowShape::Vector { mutable: bm, .. }) =
            (self.shape, other.shape)
        {
            // Different ALTREP types can expose views of the same bytes.
            return am || bm;
        }
        self.parts_conflict_with(other)
    }

    #[inline(never)]
    fn parts_conflict_with(self, other: Self) -> bool {
        match (self.shape, other.shape) {
            (BorrowShape::Lazy, BorrowShape::Lazy) => false,
            (BorrowShape::Lazy, BorrowShape::Vector { mutable, .. })
            | (BorrowShape::Vector { mutable, .. }, BorrowShape::Lazy) => mutable,
            (BorrowShape::Vector { .. } | BorrowShape::Lazy, _) => other
                .parts()
                .iter()
                .flatten()
                .any(|b| self.conflicts_with(*b)),
            _ => self
                .parts()
                .iter()
                .flatten()
                .any(|a| a.conflicts_with(other)),
        }
    }

    /// Whether one argument can borrow one R vector twice, once mutably. A
    /// vector at the top level, the common argument, can't.
    #[inline]
    fn needs_internal_check(self) -> bool {
        if self.list_depth == 0 && matches!(self.shape, BorrowShape::Vector { .. }) {
            return false;
        }
        self.nested_needs_internal_check()
    }

    #[inline(never)]
    fn nested_needs_internal_check(self) -> bool {
        if self.list_depth > 0 {
            return self.conflicts_with(self);
        }
        match self.shape {
            BorrowShape::Vector { .. } | BorrowShape::Lazy => false,
            BorrowShape::Tuple(fields) => needs_check(fields),
            // One arm converts, so the arms never borrow together.
            BorrowShape::Either(_) | BorrowShape::ChoiceOr(_) => self
                .parts()
                .iter()
                .flatten()
                .any(|arm| arm.needs_internal_check()),
        }
    }

    /// The storage the leaf conversion will request, or for a lazy handle the
    /// storage it can read: a buffer that already exists, never one built for
    /// this check. The caller has already checked a vector leaf's type and
    /// nonzero length. `None` if the storage is unknown.
    unsafe fn buffer_range(self, sexp: SEXP) -> Option<BufferRange> {
        let (sexptype, mutable) = match self.shape {
            BorrowShape::Vector {
                sexptype, mutable, ..
            } => (sexptype, mutable),
            BorrowShape::Lazy => {
                // SAFETY: the argument roots the leaf, and with it the vector
                // a wrapper holds. The buffer request below is its last use.
                let x = unsafe { crate::rvector::unwrapped(sexp) };
                return match x.type_of() {
                    SEXPTYPE::INTSXP => Some(unsafe { BufferRange::exposed::<i32>(x) }),
                    SEXPTYPE::REALSXP => Some(unsafe { BufferRange::exposed::<f64>(x) }),
                    SEXPTYPE::LGLSXP => Some(unsafe { BufferRange::exposed::<RLogical>(x) }),
                    SEXPTYPE::CPLXSXP => Some(unsafe { BufferRange::exposed::<Rcomplex>(x) }),
                    SEXPTYPE::RAWSXP => Some(unsafe { BufferRange::exposed::<u8>(x) }),
                    // Its elements exist only once they are read. A selection
                    // reads another list, which is visited instead.
                    SEXPTYPE::VECSXP
                        if x.is_altrep()
                            && unsafe { crate::rvector::selected_list(x) }.is_none() =>
                    {
                        None
                    }
                    // Not storage that a mutable slice can lend.
                    _ => Some(BufferRange { start: 0, bytes: 0 }),
                };
            }
            _ => unreachable!("only a vector or a lazy handle is a leaf"),
        };
        Some(unsafe {
            match sexptype {
                SEXPTYPE::INTSXP => BufferRange::of_vector::<i32>(sexp, mutable),
                SEXPTYPE::REALSXP => BufferRange::of_vector::<f64>(sexp, mutable),
                SEXPTYPE::LGLSXP => BufferRange::of_vector::<RLogical>(sexp, mutable),
                SEXPTYPE::CPLXSXP => BufferRange::of_vector::<Rcomplex>(sexp, mutable),
                SEXPTYPE::RAWSXP => BufferRange::of_vector::<u8>(sexp, mutable),
                // Custom metadata can describe additional storage types.
                // Keep a possible overlap when its layout is unknown.
                _ => return None,
            }
        })
    }

    fn accepts_length(self, length: R_xlen_t) -> bool {
        match self.shape {
            BorrowShape::Vector { scalar: true, .. } => length == 1,
            BorrowShape::Vector { scalar: false, .. } => length > 0,
            BorrowShape::Lazy
            | BorrowShape::Tuple(_)
            | BorrowShape::Either(_)
            | BorrowShape::ChoiceOr(_) => false,
        }
    }
}

/// Whether any conversion pair can alias, without inspecting or allocating in R.
///
/// Generated wrappers use this to skip the alias check for owned/custom
/// conversions and shared-only signatures.
#[doc(hidden)]
pub fn needs_check(borrows: &[Option<NativeBorrow>]) -> bool {
    for (i, borrow) in borrows.iter().enumerate() {
        let Some(a) = borrow else { continue };
        if a.needs_internal_check() {
            return true;
        }
        if borrows[i + 1..]
            .iter()
            .flatten()
            .any(|b| a.conflicts_with(*b))
        {
            return true;
        }
    }
    false
}

/// Keep the all-owned decision visible in the wrapper crate. With constant
/// converter metadata the array has a known length and all `None` entries
/// fold away. Inferred metadata goes through exactly the same predicate.
#[doc(hidden)]
#[inline]
pub fn needs_guard<const N: usize>(borrows: &[Option<NativeBorrow>; N]) -> bool {
    borrows.iter().any(Option::is_some) && check_borrows(borrows)
}

/// A borrowed list can require retention even without a competing argument.
fn check_borrows(borrows: &[Option<NativeBorrow>]) -> bool {
    borrows.iter().copied().any(NativeBorrow::reads_list) || needs_check(borrows)
}

/// A raw list read cannot retain a transient element through the call.
/// Inspect only ordinary lists, stopping *before* an ALTREP Elt callback.
/// Do not ask for a leaf's length or data pointer to answer this question.
unsafe fn transient(sexp: SEXP, borrow: Option<NativeBorrow>, selected: Selected<'_>) -> bool {
    let Some(borrow) = borrow else { return false };
    NativeBorrow::reads_list(Some(borrow))
        && unsafe {
            visit_argument(
                sexp,
                borrow,
                selected,
                true,
                &mut Vec::new(),
                &mut |_, _, _| false,
            )
        }
}

/// Reject every conflicting argument pair before any Rust borrow is constructed.
///
/// An `Either` anywhere in the metadata is checked against both arms. A
/// generated wrapper first calls [`assert_or_select`] and replaces a
/// prepared argument's metadata with the arm its conversion takes.
///
/// # Safety
///
/// Run on R's main thread inside an R unwind-protected wrapper. Argument SEXPs
/// must stay reachable for the whole call. Metadata must describe the actual
/// conversions of the corresponding arguments.
#[doc(hidden)]
pub unsafe fn assert_no_aliases<const N: usize>(
    args: [(SEXP, &str); N],
    borrows: [Option<NativeBorrow>; N],
) {
    unsafe { assert_prepared(args, borrows, [None; N]) }
}

/// First pass for a wrapper with one native input. There is no competing
/// argument, but children of one container can alias one another or come
/// from an uncached ALTREP list. Only a marked input needs a root scope.
///
/// # Safety
///
/// As for [`assert_no_aliases`]. If this returns true, prepare the argument
/// and check its selected inputs before constructing any native references.
#[doc(hidden)]
#[inline]
pub unsafe fn select_one(arg: (SEXP, &str), declared: Option<NativeBorrow>) -> bool {
    if NativeBorrow::may_prepare(declared) {
        unsafe { assert_or_select([arg], [declared])[0] }
    } else {
        unsafe { assert_no_aliases([arg], [declared]) };
        false
    }
}

/// First pass with multiple native inputs. All slots participate in alias
/// checks, but only arguments with a preparation can request the second pass.
/// `None` means the first pass has already checked every conflict.
///
/// # Safety
///
/// As for [`assert_no_aliases`]. `may_prepare` must include all preparable
/// arguments. For `Some`, prepare the marked candidates, then check all slots
/// with [`assert_prepared`] before constructing any native references.
#[doc(hidden)]
#[inline]
pub unsafe fn select_many<const N: usize>(
    args: [(SEXP, &str); N],
    borrows: [Option<NativeBorrow>; N],
    may_prepare: bool,
) -> Option<[bool; N]> {
    if !may_prepare {
        unsafe { assert_no_aliases(args, borrows) };
        return None;
    }
    let selected = unsafe { assert_or_select(args, borrows) };
    selected.contains(&true).then_some(selected)
}

/// The second pass of a wrapper's alias check. When a container was prepared,
/// visit the inputs retained by its elements instead of both possible arms.
///
/// # Safety
///
/// As for [`assert_no_aliases`]. A selected input must be the one that the
/// prepared conversion will use and must stay rooted throughout the call.
#[doc(hidden)]
pub unsafe fn assert_prepared<const N: usize>(
    args: [(SEXP, &str); N],
    borrows: [Option<NativeBorrow>; N],
    selected: [Selected<'_>; N],
) {
    let mut errors = Vec::new();
    // Undecided arms and custom conversions can still require an unprepared
    // list read. A second Elt need not return the object checked here.
    for (i, &(sexp, name)) in args.iter().enumerate() {
        assert!(
            !unsafe { transient(sexp, borrows[i], selected[i]) },
            "parameter `{name}` cannot borrow unprepared ALTREP list elements; pass an ordinary list \
             (an `Either` whose arm is not known before conversion is checked against both arms)"
        );
    }
    unsafe {
        for_each_conflict(&args, &borrows, &selected, false, |i, j| {
            errors.push(message(&args, &borrows, &selected, i, j))
        })
    };
    assert!(
        errors.is_empty(),
        "aliasing native arguments: {}",
        errors.join("; ")
    );
}

/// The first pass of a generated wrapper's alias check (#1504).
///
/// Checks `borrows` as [`assert_no_aliases`] does, taking both arms of every
/// `Either`. A conflict that involves an argument containing an
/// `Either` ([`NativeBorrow::selects`]) may vanish once that argument's arm is
/// known, so it raises nothing and marks the argument instead. Returns the
/// marked arguments: the wrapper prepares them, replaces their metadata with
/// what the prepared conversion borrows, and calls [`assert_prepared`],
/// which then reports every conflict that remains. With nothing marked, every
/// conflict found has already been raised. An argument that may borrow a
/// transient list element must prepare even without an alias conflict.
///
/// # Safety
///
/// As for [`assert_no_aliases`].
#[doc(hidden)]
pub unsafe fn assert_or_select<const N: usize>(
    args: [(SEXP, &str); N],
    borrows: [Option<NativeBorrow>; N],
) -> [bool; N] {
    let mut select = std::array::from_fn(|i| unsafe { transient(args[i].0, borrows[i], None) });
    let mut errors = Vec::new();
    unsafe {
        for_each_conflict(&args, &borrows, &[None; N], true, |i, j| {
            let (si, sj) = (
                NativeBorrow::selects(borrows[i]),
                NativeBorrow::selects(borrows[j]),
            );
            if si || sj {
                select[i] |= si;
                select[j] |= sj;
            } else {
                errors.push(message(&args, &borrows, &[None; N], i, j));
            }
        })
    };
    if !select.contains(&true) {
        assert!(
            errors.is_empty(),
            "aliasing native arguments: {}",
            errors.join("; ")
        );
    }
    select
}

/// Call `found(i, j)` (`i <= j`) for every argument pair whose borrows alias,
/// an argument with itself included.
///
/// # Safety
///
/// As for [`assert_no_aliases`].
unsafe fn for_each_conflict<const N: usize>(
    args: &[(SEXP, &str); N],
    borrows: &[Option<NativeBorrow>; N],
    selected: &[Selected<'_>; N],
    preparing: bool,
    mut found: impl FnMut(usize, usize),
) {
    for i in 0..N {
        let Some(a) = borrows[i] else { continue };
        for j in i..N {
            let Some(b) = borrows[j] else { continue };
            let same_arg = i == j;
            if !a.conflicts_with(b) || (same_arg && !a.needs_internal_check()) {
                continue;
            }
            let select_a = NativeBorrow::selects(Some(a));
            let select_b = NativeBorrow::selects(Some(b));
            let mut path_a = Vec::new();
            let mut path_b = Vec::new();
            let aliases = unsafe {
                visit_argument(
                    args[i].0,
                    a,
                    selected[i],
                    false,
                    &mut path_a,
                    &mut |leaf_a, indices_a, borrow_a| {
                        visit_argument(
                            args[j].0,
                            b,
                            selected[j],
                            false,
                            &mut path_b,
                            &mut |leaf_b, indices_b, borrow_b| {
                                if (same_arg && !check_pair(indices_a, indices_b, selected[i]))
                                    || !borrow_a.conflicts_with(borrow_b)
                                {
                                    return false;
                                }
                                if leaf_a == leaf_b {
                                    return true;
                                }
                                if !leaf_a.is_altrep() && !leaf_b.is_altrep() {
                                    return false;
                                }
                                // An Either may select an owned arm. Defer pointer
                                // requests until preparation establishes which arms borrow.
                                if preparing && (select_a || select_b) {
                                    return true;
                                }
                                // Building a mutable slice's buffer can change
                                // which one a lazy handle exposes: do it first.
                                let (first, last) = if borrow_a.shape == BorrowShape::Lazy {
                                    ((borrow_b, leaf_b), (borrow_a, leaf_a))
                                } else {
                                    ((borrow_a, leaf_a), (borrow_b, leaf_b))
                                };
                                match (first.0.buffer_range(first.1), last.0.buffer_range(last.1)) {
                                    (Some(a), Some(b)) => a.overlaps(b),
                                    _ => true,
                                }
                            },
                        )
                    },
                )
            };
            if aliases {
                found(i, j);
            }
        }
    }
}

/// Check each pair of positions in an argument once. An undecided
/// container and its fallback are alternatives, so their inputs cannot
/// borrow together. The fallback's own positions still meet one another.
fn check_pair(a: &[R_xlen_t], b: &[R_xlen_t], selected: Selected<'_>) -> bool {
    if a >= b {
        return false;
    }
    let Some(inputs) = selected else { return true };
    let (first, second) = (a[0].unsigned_abs(), b[0].unsigned_abs());
    first == second || second - first > inputs[second].excludes_previous
}

/// The error for a conflict between arguments `i` and `j`.
fn message<const N: usize>(
    args: &[(SEXP, &str); N],
    borrows: &[Option<NativeBorrow>; N],
    selected: &[Selected<'_>; N],
    i: usize,
    j: usize,
) -> String {
    let name_a = args[i].1;
    let name_b = args[j].1;
    let mut message = if i == j {
        format!(
            "parameter `{name_a}` contains duplicate elements or overlapping buffers, including a mutable borrow"
        )
    } else {
        format!(
            "parameters `{name_a}` and `{name_b}` borrow the same non-empty R object or overlapping native storage, and at least one borrows it mutably. Pass independent vectors"
        )
    };
    if [i, j].into_iter().any(|k| match selected[k] {
        Some(inputs) => inputs
            .iter()
            .any(|input| input.excludes_previous > 0 || input.borrow.has_either()),
        None => borrows[k].is_some_and(NativeBorrow::has_either),
    }) {
        message.push_str(
            " (an `Either` whose arm is not known before conversion is checked against both arms)",
        );
    }
    if [i, j].into_iter().any(|k| {
        borrows[k].is_some_and(|borrow| borrow.shape == BorrowShape::Lazy)
            && args[k].0.type_of() == SEXPTYPE::VECSXP
    }) {
        message.push_str(
            " (a list read during the call counts with all its elements, and an ALTREP list's \
             elements are unknown until then)",
        );
    }
    message
}

/// The original walk for an ordinary argument, or the selected inputs of
/// a prepared container. Positions distinguish different elements even when
/// they refer to the same R object. Arms of one element share a position.
#[inline]
unsafe fn visit_argument(
    sexp: SEXP,
    borrow: NativeBorrow,
    selected: Selected<'_>,
    lists_only: bool,
    path: &mut Vec<R_xlen_t>,
    visit: &mut impl FnMut(SEXP, &[R_xlen_t], NativeBorrow) -> bool,
) -> bool {
    let Some(inputs) = selected else {
        return unsafe { visit_leaves(sexp, borrow, lists_only, path, visit) };
    };
    for (index, input) in (0..).zip(inputs) {
        path.push(index);
        let found =
            unsafe { visit_leaves(input.root.get(), input.borrow, lists_only, path, visit) };
        path.pop();
        if found {
            return true;
        }
    }
    false
}

/// Visit native leaves, or just look for a list whose elements need retaining.
///
/// A plain vector, the common argument, is visited here; every other shape
/// goes to [`visit_nested`], kept out of line so this stays small enough to
/// inline into the check of a call with plain borrowed vectors.
#[inline]
unsafe fn visit_leaves(
    sexp: SEXP,
    borrow: NativeBorrow,
    lists_only: bool,
    path: &mut Vec<R_xlen_t>,
    visit: &mut impl FnMut(SEXP, &[R_xlen_t], NativeBorrow) -> bool,
) -> bool {
    if borrow.list_depth == 0
        && let BorrowShape::Vector { sexptype, .. } = borrow.shape
    {
        return !lists_only
            && sexp.type_of() == sexptype
            && borrow.accepts_length(sexp.xlength())
            && visit(sexp, path, borrow);
    }
    unsafe { visit_nested(sexp, borrow, lists_only, path, visit) }
}

/// [`visit_leaves`] for a lazy handle: the object, and for a list everything
/// in it. One leaf position covers all of it. A list can hold another one
/// many times over, so each is walked once.
unsafe fn visit_readable(
    sexp: SEXP,
    borrow: NativeBorrow,
    path: &[R_xlen_t],
    visit: &mut impl FnMut(SEXP, &[R_xlen_t], NativeBorrow) -> bool,
) -> bool {
    let mut walked = std::collections::HashSet::new();
    let mut pending = vec![sexp];
    while let Some(x) = pending.pop() {
        if visit(x, path, borrow) {
            return true;
        }
        // The argument roots ordinary list children and each map's private
        // source sidecar. A map can read its input even with no buffer of its own.
        let x = unsafe { crate::rvector::unwrapped(x) };
        if x.is_altrep() && !walked.insert(x.as_ptr()) {
            continue;
        }
        if let Some(source) = unsafe { crate::rvector::with_map(x, |source, _| source) } {
            pending.push(source);
        } else if let Some(list) = unsafe { crate::rvector::selected_list(x) } {
            pending.push(list);
        } else if x.type_of() == SEXPTYPE::VECSXP && !x.is_altrep() && walked.insert(x.as_ptr()) {
            pending.extend((0..x.xlength()).map(|i| x.vector_elt(i)));
        }
    }
    false
}

/// [`visit_leaves`] for a list, a tuple or an `Either`.
#[inline(never)]
unsafe fn visit_nested(
    sexp: SEXP,
    borrow: NativeBorrow,
    lists_only: bool,
    path: &mut Vec<R_xlen_t>,
    visit: &mut impl FnMut(SEXP, &[R_xlen_t], NativeBorrow) -> bool,
) -> bool {
    if borrow.list_depth == 0 {
        match borrow.shape {
            BorrowShape::Vector { .. } => unreachable!("visit_leaves visits a plain vector"),
            BorrowShape::Lazy => {
                return !lists_only && unsafe { visit_readable(sexp, borrow, path, visit) };
            }
            // Whichever arm converts, its leaves are among these.
            BorrowShape::Either(arms) => {
                return arms
                    .iter()
                    .flatten()
                    .any(|arm| unsafe { visit_leaves(sexp, *arm, lists_only, path, visit) });
            }
            BorrowShape::ChoiceOr(right) => {
                if sexp.type_of() == SEXPTYPE::STRSXP || sexp.is_factor() {
                    return false;
                }
                return right.is_some_and(|right| unsafe {
                    visit_leaves(sexp, right, lists_only, path, visit)
                });
            }
            BorrowShape::Tuple(_) => {}
        }
    }
    if sexp.type_of() != SEXPTYPE::VECSXP {
        return false;
    }
    // A list accessor may return a different child each time. First pass:
    // prepare once and retain each child. Second pass: if an undecided
    // arm still needs to read a list, its children have no stable identity
    // to check. Keep that conflict instead of checking a temporary copy.
    if sexp.is_altrep() {
        return true;
    }
    // One ordinary list of native vectors, often thousands of elements:
    // none of its children could themselves be a borrowed list.
    if lists_only
        && borrow.list_depth == 1
        && !NativeBorrow::reads_list(Some(NativeBorrow {
            list_depth: 0,
            ..borrow
        }))
    {
        return false;
    }
    let length = sexp.xlength();
    if borrow.list_depth == 0
        && let BorrowShape::Tuple(fields) = borrow.shape
        && usize::try_from(length).ok() != Some(fields.len())
    {
        // Conversion will report the shape error before borrowing any field.
        return false;
    }
    for index in 0..length {
        let child_borrow = if borrow.list_depth > 0 {
            NativeBorrow {
                list_depth: borrow.list_depth - 1,
                ..borrow
            }
        } else {
            let BorrowShape::Tuple(fields) = borrow.shape else {
                unreachable!()
            };
            let Some(field) = fields[index.unsigned_abs()] else {
                continue;
            };
            field
        };
        if lists_only && !NativeBorrow::reads_list(Some(child_borrow)) {
            continue;
        }
        // This is an ordinary list; the parent roots the child.
        let child = sexp.vector_elt(index);
        path.push(index);
        let found = unsafe { visit_leaves(child, child_borrow, lists_only, path, visit) };
        path.pop();
        if found {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests;
