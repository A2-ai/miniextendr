//! A saved value that comes back after `readRDS()` (#2186).
//!
//! R saves an external pointer without its address: `saveRDS()` writes the
//! pointer's protection list and tag, and `readRDS()` gives back a pointer
//! whose address is NULL. A type that is `Serialize + DeserializeOwned` (and
//! built with miniextendr-api's `serde` feature) keeps its value in that list
//! instead. The last element of its protection list is a carrier: a
//! zero-length ALTREP raw vector of a class registered for the type at
//! `R_init`. R itself calls the class's methods:
//!
//! - **`Serialized_state`**, during `serialize()`: the value encoded through
//!   the crate's serde-to-R path in its exact mode (`serde/exact.rs`, #2256),
//!   an R list the value comes back from unchanged. It
//!   reads the value through [`ExternalPtr::borrow`], so a `serialize()` that
//!   R code runs while a call holds the object mutably (a callback that saves
//!   `self`) raises the `miniextendr_borrow_conflict` error instead of
//!   reading a value under a `&mut`. A pointer without a value, or a value
//!   serde can't encode, gives no state: R writes the empty vector itself,
//!   and the reload is refused as before.
//! - **`Unserialize`**, during `unserialize()`, which loads the package (and
//!   so registers the class) first: decodes the state at once
//!   (the same exact mode) and keeps the value, or the decoding error, in the
//!   carrier. It never raises: a failure is kept for the first access.
//!
//! R reads the protection list before the pointer exists, so the value is
//! attached at the pointer's first access ([`attach`]): a method receiver, an
//! `ExternalPtr<T>` / `&T` / `&mut T` argument, or a sidecar accessor. A
//! decoding failure is refused there as a restored pointer is, with the
//! decoding error as `e$parent` ([`super::refuse_restored`]).
//!
//! A trait-ABI owner uses the same carrier and exact encoding (#2242).
//! The producer borrows its erased RefCell when saving. On reload it
//! supplies an attachment callback to the consumer, which can then request
//! the producer's current allocation and vtable through `mx_get`. The two
//! packages exchange only the R owner across that boundary.
//!
//! The derive and `impl_typed_external!` probe for both serde traits in the
//! type's own impl. A hand-written or standard-library impl can instead use
//! [`crate::register_external_snapshot!`] to probe a concrete type at
//! `R_init` (#2243). In either case [`SnapshotNone`] keeps the restored
//! refusal for a type without both traits.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::ptr::NonNull;

use super::{
    ExternalPtr, NullAddress, PROT_TYPE_ID_INDEX, PROT_USER_INDEX, PROT_VEC_LEN, TypedExternal,
    classify_null_address, release_any, saved_identity, sidecar, split_type_id, type_id_str,
    type_id_symbol,
};
use crate::abi::ErasedObject;
use crate::altrep::{ClassCell, RBase};
use crate::altrep_traits::{AltVec, Altrep};
use crate::condition::{ConditionCall, ConditionKind, ConditionParent, RCondition};
use crate::gc_protect::ProtectScope;
use crate::sys::altrep::R_altrep_class_t;
use crate::sys::{
    R_ExternalPtrAddr, R_ExternalPtrAddrFn, R_ExternalPtrProtected, R_ExternalPtrTag,
    R_MakeExternalPtr, R_MakeExternalPtrFn, R_RegisterCFinalizerEx, R_SetExternalPtrAddr,
    R_SetExternalPtrProtected, R_altrep_data1, R_altrep_data2, R_set_altrep_data1,
    R_set_altrep_data2, Rf_allocVector, Rf_install,
};
use crate::{R_xlen_t, Rboolean, SEXP, SEXPTYPE, SexpExt};

/// The class of the condition a failed decoding gives, the `e$parent` of the
/// restored refusal: the message is serde's.
pub const DECODE_ERROR_CLASS: &str = "miniextendr_decode_error";

// region: The probe

/// The carrier class of one type, registered at `R_init`. Each probe
/// has its own cell.
#[doc(hidden)]
pub struct SnapshotClass(ClassCell);

impl SnapshotClass {
    /// A class not registered yet.
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Self(ClassCell::new())
    }
}

/// How a value of `T` goes into a save and comes back from one: its carrier
/// class and the serde encoding. `T::__mx_snapshot()` gives it for a serde
/// type.
#[doc(hidden)]
pub struct Snapshot<T> {
    class: &'static SnapshotClass,
    encode: fn(&T) -> Result<SEXP, String>,
    decode: fn(SEXP) -> Result<T, String>,
}

impl<T> Clone for Snapshot<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Snapshot<T> {}

/// The receiver of the snapshot probe: the type's class cell. The derive
/// calls `(&SnapshotProbe::<Self>::new(&CLASS)).__mx_snapshot()` with
/// [`SnapshotSerde`] and [`SnapshotNone`] in scope, in the type's own
/// `TypedExternal` impl, where the type is concrete.
#[doc(hidden)]
pub struct SnapshotProbe<T>(
    // Read by the serde arm only.
    #[cfg_attr(not(feature = "serde"), allow(dead_code))] &'static SnapshotClass,
    PhantomData<fn() -> T>,
);

impl<T> SnapshotProbe<T> {
    /// The probe for `T`, whose carrier class is `class`.
    pub const fn new(class: &'static SnapshotClass) -> Self {
        Self(class, PhantomData)
    }
}

/// Snapshot probe, serde arm: `T: Serialize + DeserializeOwned`. This impl,
/// on the probe taking `&self`, matches the receiver `&SnapshotProbe<T>` by
/// value; [`SnapshotNone`] needs one more auto-ref and is reached only when
/// `T` is not serde.
///
/// The trait exists without the `serde` feature so the generated `use`
/// resolves; it then has no impl, and every type takes [`SnapshotNone`].
#[doc(hidden)]
pub trait SnapshotSerde {
    /// The type probed.
    type Value;
    /// How a value goes into a save and comes back.
    fn __mx_snapshot(&self) -> Option<Snapshot<Self::Value>>;
}

#[cfg(feature = "serde")]
impl<T> SnapshotSerde for SnapshotProbe<T>
where
    T: TypedExternal + ::serde::Serialize + ::serde::de::DeserializeOwned,
{
    type Value = T;

    fn __mx_snapshot(&self) -> Option<Snapshot<T>> {
        Some(Snapshot {
            class: self.0,
            encode: |value| crate::serde::exact::to_r_exact(value).map_err(|e| e.to_string()),
            decode: |state| crate::serde::exact::from_r_exact(state).map_err(|e| e.to_string()),
        })
    }
}

/// Snapshot probe, fallback arm: a type that is not serde has no snapshot,
/// and a pointer to it restored from a saved session is refused.
#[doc(hidden)]
pub trait SnapshotNone {
    /// The type probed.
    type Value;
    /// `None`.
    fn __mx_snapshot(&self) -> Option<Snapshot<Self::Value>>;
}

impl<T> SnapshotNone for &SnapshotProbe<T> {
    type Value = T;

    fn __mx_snapshot(&self) -> Option<Snapshot<T>> {
        None
    }
}

/// Whether `T`'s protection list ends in a carrier slot.
#[inline]
pub(crate) fn has_carrier_slot<T: TypedExternal>() -> bool {
    T::__mx_snapshot().is_some()
}

// endregion

// region: The carrier class

/// The carrier ALTREP class of `T`: a zero-length raw vector whose
/// `Serialized_state` encodes the value and whose `Unserialize` decodes it.
///
/// `data1` is the owning pointer while the value lives in it, and a holder
/// ([`Decoded`]) from `Unserialize` until the first access attaches the
/// value; `data2` is then the state that was read, which a save before the
/// first access writes back unchanged.
struct Carrier<T>(PhantomData<T>);

impl<T: TypedExternal> Altrep for Carrier<T> {
    fn length(_x: SEXP) -> R_xlen_t {
        0
    }

    const HAS_SERIALIZED_STATE: bool = true;

    fn serialized_state(x: SEXP) -> SEXP {
        // SAFETY: an ALTREP method, on R's main thread, with a carrier of `T`.
        unsafe { serialized_state::<T>(x) }
    }

    const HAS_UNSERIALIZE: bool = true;

    fn unserialize(_class: SEXP, state: SEXP) -> SEXP {
        // SAFETY: an ALTREP method, on R's main thread; `state` is rooted by
        // R's reader.
        unsafe { unserialize::<T>(state) }
    }
}

impl<T: TypedExternal> AltVec for Carrier<T> {
    // A zero-length vector's data is never read; R gives such vectors the
    // pointer 0x1 too. Without these, R's defaults would raise on a
    // `DATAPTR()` (a plain copy, a version-2 save).
    const HAS_DATAPTR: bool = true;

    fn dataptr(_x: SEXP, _writable: bool) -> *mut core::ffi::c_void {
        NonNull::<u8>::dangling().as_ptr().cast()
    }

    const HAS_DATAPTR_OR_NULL: bool = true;

    fn dataptr_or_null(_x: SEXP) -> *const core::ffi::c_void {
        NonNull::<u8>::dangling().as_ptr().cast_const().cast()
    }
}

/// The carrier class name of the type with ID `id`:
/// `miniextendr_saved:<crate>::<Type>`, without the crate version or the
/// module path ([`saved_identity`]), so a save by any version, or of a type
/// since moved to another module, finds the class. A hand-written ID
/// without a version is used whole.
fn class_name_of(id: &str) -> String {
    match saved_identity(id) {
        Some((crate_name, _, name)) => {
            // Normalize nested paths only in the carrier name. Keep the
            // existing display and diagnostic IDs of impl_typed_external!.
            let name = name.replace(" :: ", "::");
            format!("miniextendr_saved:{crate_name}::{name}")
        }
        None => format!("miniextendr_saved:{id}"),
    }
}

struct Claim {
    name: String,
    id: &'static str,
    rust_type: TypeId,
}

thread_local! {
    /// Only `R_init`, on R's main thread, claims a class name.
    static CLAIMED: RefCell<Vec<Claim>> = const { RefCell::new(Vec::new()) };

    /// A concrete probe cannot live in a blanket impl like `Vec<T>`. Keep
    /// its result in this DLL, keyed by Rust type, never by the display tag
    /// (which all `Vec<T>` share). Derived types skip this table entirely.
    static EXPLICIT: RefCell<HashMap<TypeId, Box<dyn Any>>> = RefCell::new(HashMap::new());
}

pub(super) fn registered<T: TypedExternal>() -> Option<Snapshot<T>> {
    EXPLICIT.with_borrow(|entries| {
        entries
            .get(&TypeId::of::<T>())?
            .downcast_ref::<Snapshot<T>>()
            .copied()
    })
}

/// Claims the carrier class `name` for the type with ID `id`. Two serde
/// types of one crate with the same name would share the class, and each
/// would read the other's saves, so the second one is an error naming both
/// types' paths. Claiming a name again for the same type is a no-op.
fn claim<T: 'static>(claimed: &mut Vec<Claim>, name: &str, id: &'static str) -> Result<(), String> {
    let rust_type = TypeId::of::<T>();
    match claimed.iter().find(|entry| entry.name == name) {
        Some(other) if other.id != id || other.rust_type != rust_type => {
            let path = |id| split_type_id(id).2;
            Err(format!(
                "miniextendr: the serde `ExternalPtr` types `{}` and `{}` have the same name in \
                 one crate. A saved object is found by its crate and type name, so each would \
                 read the other's saves; rename one",
                path(other.id),
                path(id),
            ))
        }
        Some(_) => Ok(()),
        None => {
            claimed.push(Claim {
                name: name.to_owned(),
                id,
                rust_type,
            });
            Ok(())
        }
    }
}

/// Registers `T`'s carrier class when `T` is serde, once. The registration
/// functions that the derive and `impl_typed_external!` emit call it from
/// `R_init` (through `MX_ALTREP_REGISTRATIONS`).
///
/// # Panics
///
/// When another serde type of `T`'s crate with `T`'s name registered its
/// class first (`claim`). `R_init` turns the panic into an R error, so the
/// package does not load.
#[doc(hidden)]
pub fn register<T: TypedExternal>() {
    let Some(snapshot) = T::__mx_snapshot() else {
        return;
    };
    register_as(snapshot, type_id_str::<T>());
}

/// Registers a hand-written or standard-library type for this package at
/// `R_init`. The package names the carrier, even for an impl from another
/// crate or a generic impl with a shared `TYPE_ID_CSTR`.
///
/// # Panics
///
/// A type needs exactly one carrier class, and each name one type. R
/// reports conflicting registrations as a package load error.
#[doc(hidden)]
pub fn register_explicit<T: TypedExternal>(snapshot: Option<Snapshot<T>>, id: &'static str) {
    let Some(snapshot) = snapshot else {
        return;
    };
    assert!(
        !super::is_type_erased::<T>(),
        "miniextendr: ExternalPtr<()> is a type-erased handle"
    );
    if let Some(existing) = T::__mx_snapshot() {
        assert!(
            std::ptr::eq(existing.class, snapshot.class),
            "miniextendr: `{id}` already has a snapshot class. Register a concrete type once. \
             #[derive(ExternalPtr)] and impl_typed_external! already do so"
        );
    }
    register_as(snapshot, id);
    EXPLICIT.with_borrow_mut(|entries| {
        entries.insert(TypeId::of::<T>(), Box::new(snapshot));
    });
}

fn register_as<T: TypedExternal>(snapshot: Snapshot<T>, id: &'static str) {
    let name = class_name_of(id);
    // Release the borrow before raising.
    let claimed = CLAIMED.with_borrow_mut(|claimed| claim::<T>(claimed, &name, id));
    if let Err(message) = claimed {
        panic!("{message}");
    }
    snapshot.class.0.get_or_init(|| {
        let name = std::ffi::CString::new(name).expect("a type ID has no NUL byte");
        // SAFETY: during `R_init`, after the package name and DLL are set.
        let class = unsafe {
            crate::altrep::make_class_by_base(
                name.as_ptr(),
                crate::AltrepPkgName::as_ptr(),
                RBase::Raw,
            )
        };
        // SAFETY: a fresh raw class.
        unsafe {
            crate::altrep_bridge::install_base::<Carrier<T>>(class);
            crate::altrep_bridge::install_vec::<Carrier<T>>(class);
        }
        class
    });
}

/// `T`'s registered carrier class, if `T` is serde and its class is
/// registered (it is not while the wrappers are generated).
fn carrier_class<T: TypedExternal>() -> Option<(Snapshot<T>, R_altrep_class_t)> {
    let snapshot = T::__mx_snapshot()?;
    let class = snapshot.class.0.get()?;
    Some((snapshot, class))
}

/// Puts a carrier for the value `owner` holds in the last slot of its new
/// protection list. A construction site calls it after the address is set.
///
/// # Safety
///
/// On R's main thread, with `owner` a rooted pointer built for a `T` whose
/// protection list is `prot_vec_len::<T>()` long.
pub(super) unsafe fn init_carrier<T: TypedExternal>(owner: SEXP) {
    let Some((_, class)) = carrier_class::<T>() else {
        return;
    };
    // `R_new_altrep` protects its data while it allocates; the owner roots
    // the protection list.
    let carrier = unsafe { class.new_altrep(owner, SEXP::nil()) };
    let prot = unsafe { R_ExternalPtrProtected(owner) };
    prot.set_vector_elt(prot.xlength() - 1, carrier);
}

// endregion

// region: Saving and reading back

/// What `Unserialize` decoded: the value until the first access takes it, or
/// the condition decoding raised. The holder pointer in the carrier's `data1`
/// owns it, freed by the ordinary finalizer.
type Decoded<T> = RefCell<Option<Result<T, ConditionParent>>>;

/// The decoded value a holder pointer owns, when `holder` is one for `T`.
///
/// # Safety
///
/// On R's main thread with a valid `holder`.
unsafe fn decoded<'a, T: TypedExternal>(holder: SEXP) -> Option<&'a Decoded<T>> {
    // A live owner has a symbol tag. In particular a trait-ABI address
    // must never be treated as an Any allocation.
    if holder.type_of() != SEXPTYPE::EXTPTRSXP || !unsafe { R_ExternalPtrTag(holder) }.is_nil() {
        return None;
    }
    let any_raw = unsafe { R_ExternalPtrAddr(holder) }.cast::<Box<dyn Any>>();
    if any_raw.is_null() {
        return None;
    }
    unsafe { &*any_raw }.downcast_ref::<Decoded<T>>()
}

/// `Serialized_state`: the state of the carrier `x`.
///
/// # Safety
///
/// On R's main thread, with `x` a carrier of `T`.
unsafe fn serialized_state<T: TypedExternal>(x: SEXP) -> SEXP {
    let data1 = unsafe { R_altrep_data1(x) };
    // Read back and not attached yet (or not decodable): save what was read.
    if unsafe { decoded::<T>(data1) }.is_some() {
        return unsafe { R_altrep_data2(x) };
    }
    let Some(snapshot) = T::__mx_snapshot() else {
        return SEXP::null();
    };
    if data1.type_of() != SEXPTYPE::EXTPTRSXP {
        return SEXP::null();
    }
    if unsafe { R_ExternalPtrTag(data1) == crate::mx_abi::get_tag() } {
        let ptr = unsafe { R_ExternalPtrAddr(data1) };
        if ptr.is_null() {
            return SEXP::null();
        }
        // SAFETY: only the producer's init_carrier::<T> and install::<T>
        // set this carrier's data1 to its erased owner. The carrier keeps
        // that owner live across encoding, including nested R allocations.
        let value = unsafe { ErasedObject::<T>::snapshot_value(ptr.cast()) };
        return (snapshot.encode)(&value).unwrap_or(SEXP::null());
    }
    // SAFETY: on R's main thread with an EXTPTRSXP; the handle is borrowed,
    // the carrier's owner roots the pointer.
    let Some(ptr) = (unsafe { ExternalPtr::<T>::wrap_sexp(data1) }) else {
        return SEXP::null();
    };
    // A running call holding the value mutably raises
    // `miniextendr_borrow_conflict` here, which aborts the `serialize()`.
    let value = ptr.borrow();
    // A value serde can't encode: no state, so R writes the empty vector and
    // the reload is refused, as before the type was serde.
    (snapshot.encode)(&value).unwrap_or(SEXP::null())
}

/// `Unserialize`: decodes `state` into a holder and returns a carrier
/// holding it. A decode error stays with the holder until first access;
/// interrupts and restarts keep their normal R behavior.
///
/// # Safety
///
/// On R's main thread, during `unserialize()`, after `T`'s class was
/// registered (R loads the package first); `state` is rooted.
unsafe fn unserialize<T: TypedExternal>(state: SEXP) -> SEXP {
    let (snapshot, class) =
        carrier_class::<T>().expect("R unserializes a carrier only after its class is registered");
    let decoded: Decoded<T> = RefCell::new(Some(decode(snapshot.decode, state)));
    let inner: Box<dyn Any> = Box::new(decoded);
    let any_raw = Box::into_raw(Box::new(inner));
    // Own the allocation until the finalizer that frees it is registered.
    let allocation = unsafe { Box::from_raw(any_raw) };
    let scope = unsafe { ProtectScope::new() };
    let holder = unsafe { R_MakeExternalPtr(std::ptr::null_mut(), SEXP::nil(), SEXP::nil()) };
    unsafe { scope.protect(holder) };
    unsafe { R_RegisterCFinalizerEx(holder, Some(release_any), Rboolean::TRUE) };
    let any_raw = Box::into_raw(allocation);
    unsafe { R_SetExternalPtrAddr(holder, any_raw.cast()) };
    let carrier = unsafe { class.new_altrep(holder, state) };
    unsafe { scope.protect(carrier) };
    // Install a fresh producer callback, never a saved address. The consumer
    // can find it through the carrier without knowing T or linking serde.
    let restore: Restore = attach_erased::<T>;
    // SAFETY: R stores function pointers as DL_FUNC. restore_erased reverses
    // this cast only for our versioned interface bound to this carrier.
    let callback = unsafe {
        R_MakeExternalPtrFn(
            Some(std::mem::transmute::<
                Restore,
                unsafe extern "C-unwind" fn() -> *mut std::ffi::c_void,
            >(restore)),
            Rf_install(RESTORE_TAG.as_ptr()),
            carrier,
        )
    };
    unsafe { R_SetExternalPtrProtected(holder, callback) };
    carrier
}

/// Catch R errors outside the decoder's unwind boundary so its Rust values
/// have dropped by the time the R error handler receives the condition.
fn decode<T>(decode: fn(SEXP) -> Result<T, String>, state: SEXP) -> Result<T, ConditionParent> {
    struct Decode<T> {
        decode: fn(SEXP) -> Result<T, String>,
        state: SEXP,
        result: Option<std::thread::Result<Result<T, String>>>,
    }

    unsafe extern "C-unwind" fn run<T>(data: *mut std::ffi::c_void) -> SEXP {
        let data = unsafe { &mut *data.cast::<Decode<T>>() };
        data.result = Some(crate::unwind_protect::run_r_unwind_protect(|| {
            (data.decode)(data.state)
        }));
        SEXP::nil()
    }

    let mut data = Decode {
        decode,
        state,
        result: None,
    };
    // SAFETY: R roots the serialized state throughout its ALTREP callback.
    // The inner boundary resumes R exits inside the enclosing R error handler.
    unsafe { crate::expression::try_call_with_handlers(run::<T>, (&raw mut data).cast()) }?;
    let decoding_failed = |message: String| RCondition {
        kind: ConditionKind::Error,
        message,
        class: vec![DECODE_ERROR_CLASS.to_owned()],
        call: ConditionCall::None,
        ..Default::default()
    };
    match data.result.expect("decoder returned without an outcome") {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(message)) => Err(decoding_failed(message).into()),
        Err(payload) => match payload.downcast::<RCondition>() {
            Ok(condition) => Err(ConditionParent::Rust(condition)),
            Err(payload) => Err(decoding_failed(
                crate::unwind_protect::panic_payload_to_string(&*payload).into_owned(),
            )
            .into()),
        },
    }
}

// endregion

// region: Attaching at first access

/// What [`attach`] did with a pointer without an address.
pub(crate) enum Attach {
    /// The decoded value is in the pointer now.
    Attached,
    /// The save could not be decoded; the pointer stays without a value.
    Failed,
    /// No carrier of `T`: not a serde type, a save without one (a version-2
    /// save, one read where the package was missing), or not a save of `T`.
    NoCarrier,
}

/// The carrier of `sexp`'s saved protection list, and what it decoded, when
/// `sexp` is a save of `T` with one.
///
/// # Safety
///
/// On R's main thread, with `sexp` a valid `EXTPTRSXP` without an address.
unsafe fn saved_carrier<'a, T: TypedExternal>(sexp: SEXP) -> Option<(SEXP, &'a Decoded<T>)> {
    let (_, class) = carrier_class::<T>()?;
    if !matches!(
        unsafe { classify_null_address::<T>(sexp) },
        NullAddress::Restored | NullAddress::OtherVersion { .. }
    ) {
        return None;
    }
    let saved = unsafe { R_ExternalPtrProtected(sexp) };
    let len = saved.xlength();
    if saved.type_of() != SEXPTYPE::VECSXP || len <= PROT_VEC_LEN {
        return None;
    }
    let carrier = saved.vector_elt(len - 1);
    if !unsafe { class.inherits(carrier) } {
        return None;
    }
    let decoded = unsafe { decoded::<T>(R_altrep_data1(carrier)) }?;
    Some((carrier, decoded))
}

/// The condition decoding `sexp`'s save raised, when `T` is serde and the
/// save carries a value it could not decode.
///
/// # Safety
///
/// As [`saved_carrier`].
pub(crate) unsafe fn decode_failure<T: TypedExternal>(sexp: SEXP) -> Option<ConditionParent> {
    let (_, decoded) = unsafe { saved_carrier::<T>(sexp) }?;
    match &*decoded.borrow() {
        Some(Err(cause)) => Some(cause.clone()),
        _ => None,
    }
}

/// Gives `sexp`, a pointer without an address, the value its save decoded,
/// when `T` is serde and the save carries one (#2186): the first access of a
/// pointer `readRDS()` gave back. Raises nothing: a failure stays in the
/// carrier, for the caller's refusal ([`super::refuse_restored`]) to name as
/// `e$parent`.
///
/// The pointer gets a protection list in this version's layout, as a save by
/// any version of the crate is attached: its type ID and slot names, the
/// saved user slot, for each `Sidecar` field the saved slot of its R name
/// (#2187) or else the decoded value's pending value (`#[serde(skip)]` gives
/// the field's `Default`), and the carrier, which holds the pointer from now
/// on.
///
/// # Safety
///
/// On R's main thread, with `sexp` a valid `EXTPTRSXP` without an address,
/// rooted for the call.
#[cold]
pub(crate) unsafe fn attach<T: TypedExternal>(sexp: SEXP) -> Attach {
    let Some((carrier, decoded)) = (unsafe { saved_carrier::<T>(sexp) }) else {
        return Attach::NoCarrier;
    };
    unsafe { attach_value::<T>(sexp, carrier, decoded, Storage::Plain) }
}

#[derive(Clone, Copy)]
enum Storage {
    Plain,
    Erased,
}

// This interface crosses DLL boundaries. It carries only the R owner.
// The decoded Rust value, its vtable and its destructor stay in the producer.
type Restore = unsafe extern "C-unwind" fn(SEXP);
const RESTORE_TAG: &std::ffi::CStr = c"miniextendr::restore_erased/v1";

/// Ask the producer to attach its saved value on the first trait lookup.
/// No callback is present for old saves, non-serde types or a cleared owner.
///
/// # Safety
/// On R's main thread. `owner` is an EXTPTRSXP with the trait-ABI tag
/// and a null address. Its protection list and the holder must be local
/// storage, never an ALTREP list that can run code on element access.
#[cold]
pub(crate) unsafe fn restore_erased(owner: SEXP) {
    let scope = unsafe { ProtectScope::new() };
    unsafe { scope.protect(owner) };
    let prot = unsafe { R_ExternalPtrProtected(owner) };
    if prot.type_of() != SEXPTYPE::VECSXP || prot.is_altrep() || prot.xlength() <= PROT_VEC_LEN {
        return;
    }
    let carrier = prot.vector_elt(prot.xlength() - 1);
    if carrier.type_of() != SEXPTYPE::RAWSXP || !carrier.is_altrep() {
        return;
    }
    let holder = unsafe { R_altrep_data1(carrier) };
    if holder.type_of() != SEXPTYPE::EXTPTRSXP || !unsafe { R_ExternalPtrTag(holder) }.is_nil() {
        return;
    }
    let callback = unsafe { R_ExternalPtrProtected(holder) };
    if callback.type_of() != SEXPTYPE::EXTPTRSXP
        || unsafe { R_ExternalPtrProtected(callback) } != carrier
        || unsafe { R_ExternalPtrTag(callback) != Rf_install(RESTORE_TAG.as_ptr()) }
    {
        return;
    }
    if let Some(func) = unsafe { R_ExternalPtrAddrFn(callback) } {
        // SAFETY: reverse the producer's DL_FUNC cast above. The callback
        // tag identifies this exact signature and its prot links back to
        // the live carrier built by Unserialize in this session.
        let restore = unsafe {
            std::mem::transmute::<unsafe extern "C-unwind" fn() -> *mut std::ffi::c_void, Restore>(
                func,
            )
        };
        // A producer can resume an R exit. Let the consumer's Rust frames
        // unwind just as they do across a trait method call (#1507).
        unsafe {
            crate::trait_abi::call_shim(|| {
                restore(owner);
                SEXP::nil()
            });
        }
    }
}

/// # Safety
/// Called only by restore_erased on a rooted, addressless trait owner
/// with its ordinary protection list and this producer's callback.
unsafe extern "C-unwind" fn attach_erased<T: TypedExternal>(owner: SEXP) {
    crate::unwind_protect::with_r_unwind_protect_or_raise(
        || unsafe { install_erased::<T>(owner) },
        None,
    );
}

// SAFETY: the owner meets attach_erased's requirements. Run within the
// producer's own R unwind boundary before calling user sidecar hooks.
unsafe fn install_erased<T: TypedExternal>(owner: SEXP) {
    let Some((_, class)) = carrier_class::<T>() else {
        return;
    };
    let prot = unsafe { R_ExternalPtrProtected(owner) };
    let id = prot.vector_elt(PROT_TYPE_ID_INDEX);
    if id.type_of() != SEXPTYPE::SYMSXP
        || !matches!(
            super::classify_saved_type::<T>(id),
            NullAddress::Restored | NullAddress::OtherVersion { .. }
        )
    {
        return;
    }
    let carrier = prot.vector_elt(prot.xlength() - 1);
    if !unsafe { class.inherits(carrier) } {
        return;
    }
    if let Some(decoded) = unsafe { decoded::<T>(R_altrep_data1(carrier)) } {
        // A missing value or decode error leaves the address null. mx_get
        // and mx_query retain their existing refusal contract.
        unsafe { attach_value::<T>(owner, carrier, decoded, Storage::Erased) };
    }
}

/// # Safety
/// The typed carrier belongs to this rooted, addressless owner. The caller
/// checked its tag for the requested storage layout before entering.
unsafe fn attach_value<T: TypedExternal>(
    sexp: SEXP,
    carrier: SEXP,
    decoded: &Decoded<T>,
    storage: Storage,
) -> Attach {
    let value = {
        let mut slot = decoded.borrow_mut();
        match slot.take() {
            Some(Ok(value)) => value,
            failed @ Some(Err(_)) => {
                *slot = failed;
                return Attach::Failed;
            }
            None => return Attach::NoCarrier,
        }
    };
    unsafe { install::<T>(sexp, carrier, value, storage) };
    Attach::Attached
}

/// Puts `value` in `sexp`, as construction puts a new value in a new pointer
/// (the finalizer first, then the address), with the protection list
/// [`attach`] describes.
///
/// # Safety
///
/// As [`attach`]; `carrier` is the last element of `sexp`'s saved list.
unsafe fn install<T: TypedExternal>(sexp: SEXP, carrier: SEXP, value: T, storage: Storage) {
    let saved = unsafe { R_ExternalPtrProtected(sexp) };
    let scope = unsafe { ProtectScope::new() };
    // Detached from `sexp` below, the saved list stays rooted by the scope
    // while its slots are read.
    unsafe { scope.protect(saved) };
    let prot = unsafe { Rf_allocVector(SEXPTYPE::VECSXP, super::prot_vec_len::<T>()) };
    unsafe { scope.protect(prot) };
    prot.set_vector_elt(PROT_TYPE_ID_INDEX, unsafe { type_id_symbol::<T>() });
    prot.set_vector_elt(PROT_USER_INDEX, saved.vector_elt(PROT_USER_INDEX));
    if T::R_SLOT_COUNT > 0 {
        unsafe { sidecar::name_slots::<T>(prot) };
    }
    unsafe { R_SetExternalPtrProtected(sexp, prot) };
    // A field the save has a slot for keeps it; the others take the decoded
    // value's pending value, rooted until the slot holds it (#2216).
    value.__mx_visit_sidecars(
        &mut |index, name, field| match saved_field_slot(saved, index, name) {
            Some(at) => prot.set_vector_elt(sidecar::prot_index(index), saved.vector_elt(at)),
            None => field.__mx_flush(prot, index),
        },
    );
    sidecar::discard_pending_sidecars(&value);
    prot.set_vector_elt(prot.xlength() - 1, carrier);
    unsafe { R_set_altrep_data1(carrier, sexp) };
    unsafe { R_set_altrep_data2(carrier, SEXP::nil()) };

    if let Storage::Erased = storage {
        // SAFETY: this is the same header, RefCell layout and producer
        // query function the derive uses in __mx_wrap_T. Register first
        // so an R allocation failure cannot strand an erased allocation.
        unsafe {
            R_RegisterCFinalizerEx(
                sexp,
                Some(crate::mx_abi::mx_externalptr_finalizer),
                Rboolean::TRUE,
            );
            let ptr = ErasedObject::into_raw(value, &ErasedObject::<T>::__MX_BASE);
            R_SetExternalPtrAddr(sexp, ptr.cast());
        }
        return;
    }

    // Own the allocation until the finalizer that frees it is registered.
    let allocation = Box::new(ExternalPtr::<T>::erase(value));
    unsafe { R_RegisterCFinalizerEx(sexp, Some(release_any), Rboolean::TRUE) };
    let any_raw = Box::into_raw(allocation);
    unsafe { R_SetExternalPtrAddr(sexp, any_raw.cast()) };
}

/// The position in the saved list `saved` of `Sidecar` field `index`, named
/// `name`: by name ([`sidecar::saved_slot`]), or, in a list without slot
/// names (a version whose type had no `Sidecar` field), by position, short
/// of the carrier in the last slot.
fn saved_field_slot(saved: SEXP, index: usize, name: &str) -> Option<R_xlen_t> {
    if sidecar::has_slot_names(saved) {
        sidecar::saved_slot(saved, index, name)
    } else {
        Some(sidecar::prot_index(index)).filter(|&at| at < saved.xlength() - 1)
    }
}

// endregion

#[cfg(test)]
mod tests;
