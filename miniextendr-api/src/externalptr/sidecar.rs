//! Typed sidecar fields: [`Sidecar<T>`] keeps a Rust-typed value in the
//! external pointer's `prot` list.
//!
//! A Rust struct cannot root an R value: the GC doesn't trace Rust memory, so
//! a `SEXP` stored in a struct field is freed as soon as R drops its own
//! references. A `Sidecar<T>` field holds no data of its own once the struct
//! is wrapped. Its value lives in the external pointer's protection list,
//! after the type ID and the user slot, so the pointer roots it for as long as
//! the pointer is reachable, and `saveRDS()` writes it with the pointer. The
//! struct holds nothing that points back at its pointer: the value is read
//! and written through the `ExternalPtr<T>` handle, which keeps the pointer
//! alive for as long as it exists (#1856).
//!
//! The type is named in one place (this module) and re-exported from
//! [`crate::externalptr`]; its final name is #1857.

use std::any::{Any, TypeId};
use std::cell::{Ref, RefCell, RefMut};
use std::collections::HashMap;
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

use super::{
    NO_HANDLE_CLASS, PROT_TYPE_ID_INDEX, PROT_VEC_LEN, TypedExternal, receiver_class,
    refuse_restored, unwrap_class_handle,
};
use crate::condition::{ConditionKind, RCondition};
use crate::from_r::TryFromSexp;
use crate::into_r::IntoR;
use crate::sys::{R_ExternalPtrAddr, R_ExternalPtrProtected};
use crate::{R_xlen_t, SEXP, SEXPTYPE, SexpExt};

// region: Sidecar<T>

/// A sidecar field whose value R roots: it lives in the external pointer's
/// protection list, typed as `T` on the Rust side.
///
/// Declare it as `#[r_data] pub keys: Sidecar<Vec<i32>>` on a
/// `#[derive(ExternalPtr)]` struct. The derive generates accessors as
/// associated functions of the struct, with the field's visibility. They take
/// an owner handle, which keeps the pointer alive, not the struct:
///
/// | `#[r_data(...)]` | Rust accessors |
/// |---|---|
/// | `ref` | `fn keys(ptr: &impl SidecarOwner<Self>) -> T` |
/// | `mut` | `fn set_keys(ptr: &mut impl SidecarOwnerMut<Self>, value: T)` |
/// | `ref, mut`, or a bare `#[r_data]` | both |
///
/// Rust code sees no `SEXP`s, slot indices or other R plumbing: a plain
/// `fn new() -> Self` constructor fills the field with [`Sidecar::new`], and
/// a method that needs the value takes a view as its receiver
/// (`self: ExternalPtrRef<'_, Self>` / `mut self: ExternalPtrMut<'_, Self>`)
/// and calls `Self::keys(&self)` / `Self::set_keys(&mut self, v)`; other Rust
/// code writes `Engine::keys(&ptr)`. The R side keeps its own accessors whatever the
/// option: for a `pub` field, `Type_get_keys(x)` / `Type_set_keys(x, value)`,
/// an R6 active binding (`r6(r_data_accessors)`), an S7 property
/// (`s7(r_data_accessors)`), or `x$keys` / `x$keys <- value` on an S3, S4 or
/// env class (`s3(r_data_accessors)` & co.). The R setter validates the new
/// value with `TryFromSexp::<T>` and stores the value R gave.
///
/// ```ignore
/// #[derive(ExternalPtr)]
/// #[externalptr(r6)]
/// pub struct Engine {
///     n: i32,
///     #[r_data] _r: RSidecar,
///     #[r_data(ref, mut)] pub keys: Sidecar<Vec<i32>>,
///     #[r_data(ref)] pub labels: Sidecar<Vec<String>>,
///     #[r_data(ref, mut)] cache: Sidecar<Option<List>>,
/// }
///
/// #[miniextendr(r6(r_data_accessors))]
/// impl Engine {
///     pub fn new(n: i32) -> Self {
///         Engine {
///             n,
///             _r: RSidecar,
///             keys: Sidecar::new((1..=n).collect()),
///             labels: Sidecar::new(vec![]),
///             cache: Sidecar::default(),
///         }
///     }
///     pub fn key_count(self: ExternalPtrRef<'_, Self>) -> usize { Self::keys(&self).len() }
///     pub fn remember(mut self: ExternalPtrMut<'_, Self>, value: List) {
///         Self::set_cache(&mut self, Some(value))
///     }
/// }
///
/// // From any other Rust code holding the handle:
/// let mut ptr = ExternalPtr::new(Engine::new(3));
/// Engine::set_keys(&mut ptr, vec![9]);
/// assert_eq!(Engine::keys(&ptr), vec![9]);
/// ```
///
/// The accessors take [`super::ExternalPtrRef`] / [`super::ExternalPtrMut`]
/// views (receivers, arguments, `borrow()` / `borrow_mut()`) or an
/// `ExternalPtr`, which they borrow for the call: shared for the getter,
/// exclusive for the setter. A plain `&self` receiver has no route back to
/// an R owner.
///
/// # Values
///
/// - `T: IntoR + TryFromSexp`, with `T::Error: Display` for the getter's panic
///   message.
/// - A getter converts the slot with `TryFromSexp`, so a converting type
///   (`Vec<i32>`, `String`) copies on every read. A conversion failure is a
///   panic naming the field and the type; the framework turns it into an R
///   error.
/// - `Sidecar<SEXP>` and `Sidecar<List>` keep an
///   arbitrary R object unconverted. The getter returns a view that the slot
///   roots only until the next write to that field; don't hold it across one.
/// - A `DataFrame` has its own root and can be stored directly.
/// - [`Sidecar::new`] converts its value with `IntoR` at once and roots the
///   R object it gives until a slot holds it (#2216). A fresh `SEXP` or list
///   passed to it is safe from that moment; it needs its own protection only
///   before the call.
///
/// # Lifecycle
///
/// - **Pending.** [`Sidecar::new(v)`](Sidecar::new) and [`Default`]
///   (`Sidecar::new(T::default())`) convert `v` to its R object and hold it
///   as a pending value in the struct, rooted in a main-thread pool until a
///   slot holds it or the last copy drops. `Sidecar::<SEXP>::default()` holds
///   R's `NULL`, and so does a conversion that gives a C null pointer
///   (`SEXP::null()`). That is the only state a `Sidecar` has: before the
///   struct is wrapped, after `*ptr = Engine::new(..)`, after
///   `ExternalPtr::into_inner`. They run on R's main thread; any other
///   thread panics. A `Sidecar` is `!Send`, so a pending value, and the
///   struct holding it, stays on R's main thread, where its last copy drops.
/// - **Flushed when wrapped.** `ExternalPtr::new` and the trait ABI's `mx_wrap`
///   move every pending value into the pointer's protection list. From then
///   on the value lives in R only, and the field is empty.
/// - **Flushed on every access to the field.** The handle getter and setter,
///   and the R getter and setter, first move that field's pending value into
///   its slot (the setters drop it: the write supersedes it). So
///   `*ptr.borrow_mut() = Engine::new(..)` or
///   `ptr.borrow_mut().keys = Sidecar::new(v)` takes effect at the next
///   access from either side. A
///   `saveRDS()` before any access writes the old slot value.
/// - **Loaded when the value leaves its pointer.** `ExternalPtr::into_inner`
///   and `into_raw` read each slot of the pointer being consumed back into its
///   field as a pending value (unless one is pending already), rooted as a
///   new one is, so wrapping the value again keeps the values.
/// - **A `self -> Self` method** leaves the values in the pointer across the
///   call; the write-back flushes only what the method set with
///   `Sidecar::new`. `Self { n: .., ..self }` keeps the values,
///   `Self::new(..)` replaces them.
/// - **Clone.** `Sidecar::clone` shares the pending R object and its root,
///   which is none once the struct is wrapped. `ExternalPtr::clone` and
///   `clone_from` copy the slot values as R objects, so the two pointers
///   share them until one side writes the field: every write replaces the
///   slot, and R copies a shared value before modifying it in place. A struct
///   cloned outside its handle carries no sidecar values; clone the handle.
/// - **`*ptr = new` and `mem::swap(&mut *a, &mut *b)`** are plain Rust
///   moves. The sidecar values stay in each pointer's protection list; only
///   pending values travel with the struct.
/// - **After `readRDS()`** a type that derives `Serialize` and
///   `Deserialize` gets its value back at the first access, and the slots
///   the save kept with it (#2186). Any other type has no Rust value. The
///   standalone R accessors (`Type_get_f()` / `Type_set_f()`), the R6 active bindings and
///   the S7 properties read and write the protection list directly, checked
///   by the type ID stored with it. The `$` / `[[` / `$<-` / `[[<-` field
///   methods of `s3(r_data_accessors)` & co. refuse the restored pointer
///   instead, with the classed restored-object errors: they pass
///   `require_live` to the same accessor (#1891).
///
/// Use the accessors on R's main thread only. Off the main thread an
/// accessor panics with a clear message before it touches R.
///
/// # A save names the values by their R names
///
/// A saved object (`saveRDS()`, `serialize()`) stores one slot per `Sidecar`
/// field, named after the field's R name: the `#[r_data(name = "..")]` value,
/// else the Rust field name (#2187, #2215). After a reload, the standalone R
/// accessors, the R6 bindings, the S7 properties and a serde type's restored
/// value (#2186) find each field's slot by that name. So the R name is the
/// save format:
///
/// - Reordering, adding or removing `Sidecar` fields keeps earlier saves
///   readable. A field the save has no slot for raises the classed
///   [`RESTORED_MISSING_SLOT_CLASS`](super::RESTORED_MISSING_SLOT_CLASS)
///   error from an R accessor; a serde type's restored value gets the
///   field's [`Sidecar`] from its decoded struct instead.
/// - Renaming the Rust field keeps them readable too, as long as the R name
///   stays: a field without `name = ..` keeps its old ident as
///   `#[r_data(name = "old")]`.
/// - Renaming the R name orphans the field's slot in every earlier save: the
///   field reads as one the save lacks.
/// - Retyping a field keeps its name, so an earlier save's slot is read as the
///   new type; a getter that can't convert it panics naming the field.
///
/// A save from another version of the crate (the `version` in its
/// `Cargo.toml`, which the stored type ID records) is refused with the classed
/// `miniextendr_restored_other_version` error (#1872), unless the type
/// derives serde and serde reads the save (#2186).
///
/// # Methods that need sidecar values take a view
///
/// A `&self` / `&mut self` method sees the struct, which holds no reference
/// to its pointer, so it can't reach the values. Take a view instead:
/// `self: ExternalPtrRef<'_, Self>` to read, `mut self: ExternalPtrMut<'_, Self>`
/// to write (`Deref` still gives the struct fields). The same holds for a
/// struct moved out of its pointer through `&mut` (`mem::replace`,
/// `mem::take`): it carries nothing to follow, so nothing can read a freed R
/// object (#1856). A trait method takes its owner as
/// `self: ExternalPtrRef<'_, Self>` or `self: ExternalPtrMut<'_, Self>`
/// ([`ExternalPtrRef`](crate::ExternalPtrRef)), over an `ExternalPtr` or a
/// trait-ABI object, and passes it to the same accessors. A `&self` trait
/// method sees only the struct. On an ALTREP family derive, use
/// `#[altrep(reader = MyReader)]` and implement `AltrepLen` and the family
/// data trait on `MyReader<'_>`. Pass `&self.owner` to the struct's getters.
/// ALTREP derives emit no R class field wrappers.
///
/// A plain `SEXP` field under `#[r_data]` is a compile error: nothing would
/// root it. Use `Sidecar<SEXP>`.
pub struct Sidecar<T> {
    /// The value the field holds while it is not in a pointer's slot.
    pending: RefCell<Option<Pending>>,
    /// The field's type: its accessors convert the slot to it, and the
    /// struct's auto traits follow it as if it held a `T`.
    _value: PhantomData<T>,
}

/// A value on its way into a slot: its R object, rooted from the moment the
/// `Sidecar` holds it until a slot owns the GC edge (#2216).
#[derive(Clone)]
struct Pending {
    sexp: SEXP,
    root: Rc<PendingRoot>,
}

/// Shared by the clones of a pending value: cloning needs no R call, and the
/// last copy releases the root. `Rc` keeps a `Sidecar`, and so the struct
/// holding it, on R's main thread, where the release happens.
struct PendingRoot(crate::protect_pool::ProtectKey);

impl Drop for PendingRoot {
    fn drop(&mut self) {
        let key = self.0;
        crate::with_r_thread(move || super::unroot_owned(key));
    }
}

impl<T: IntoR + 'static> Sidecar<T> {
    /// A sidecar field holding `value`, pending until the struct is wrapped
    /// in an `ExternalPtr`.
    ///
    /// Converts `value` with `IntoR` and roots the R object until a slot
    /// holds it, so a fresh R value is safe from here on. A C null pointer
    /// (`SEXP::null()`) is stored as R's `NULL`.
    ///
    /// # Panics
    ///
    /// Off R's main thread, before converting; or when the conversion fails.
    pub fn new(value: T) -> Self {
        // Converts `value` and roots its R object on R's main thread (#2216).
        assert!(
            crate::is_r_main_thread(),
            "`Sidecar::new` converts its value on R's main thread: call it there, \
             not from a thread the package spawned",
        );
        // `root_owned` roots the fresh object across the pool's growth.
        let (sexp, key) = crate::with_r_thread(move || {
            let sexp = value.into_sexp();
            // A C null pointer in a slot crashes the getters and `serialize()`.
            let sexp = if sexp.is_null_ptr() {
                SEXP::nil()
            } else {
                sexp
            };
            (sexp, super::root_owned(sexp))
        });
        Self {
            pending: RefCell::new(Some(Pending {
                sexp,
                root: Rc::new(PendingRoot(key)),
            })),
            _value: PhantomData,
        }
    }
}

impl<T> Sidecar<T> {
    /// Drops a pending value, which a write to the slot supersedes.
    fn discard_pending(&self) {
        *self.pending.borrow_mut() = None;
    }

    /// Moves a pending value into slot `index` of `prot`, if there is one.
    /// On R's main thread; `set_vector_elt` allocates nothing.
    fn flush_into(&self, prot: SEXP, index: usize) {
        let Some(Pending { sexp, root }) = self.pending.borrow_mut().take() else {
            return;
        };
        prot.set_vector_elt(prot_index(index), sexp);
        // The slot owns the GC edge now.
        drop(root);
    }

    /// Reads slot `index` of `prot` back into the field as its pending value,
    /// unless one is pending already. On R's main thread.
    fn load_from(&self, prot: SEXP, index: usize) {
        if self.pending.borrow().is_some() {
            return;
        }
        // The old owner still roots the slot while the pool grows. Root the
        // slot itself, not the old protection list, so independent pending
        // fields do not retain one another's values.
        let sexp = prot.vector_elt(prot_index(index));
        *self.pending.borrow_mut() = Some(Pending {
            sexp,
            root: Rc::new(PendingRoot(super::root_owned(sexp))),
        });
    }
}

impl<T> Clone for Sidecar<T> {
    /// A `Sidecar` sharing this field's pending R object, and its root, if
    /// any. The value in a pointer's slot is not copied: clone the
    /// `ExternalPtr`.
    fn clone(&self) -> Self {
        Self {
            pending: RefCell::new(self.pending.borrow().clone()),
            _value: PhantomData,
        }
    }
}

impl<T: Default + IntoR + 'static> Default for Sidecar<T> {
    /// `Sidecar::new(T::default())`.
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> fmt::Debug for Sidecar<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sidecar")
            .field("pending", &self.pending.borrow().is_some())
            .finish()
    }
}

/// The element of `prot` at `at`, the slot of `Sidecar` field `name`,
/// converted to `T`.
fn convert_slot<T: TryFromSexp<Access: crate::from_r::access::RawReadable>>(
    prot: SEXP,
    at: R_xlen_t,
    name: &str,
    owner_type: &str,
) -> T
where
    <T as TryFromSexp>::Error: fmt::Display,
{
    let slot = prot.vector_elt(at);
    match T::try_from_sexp(slot) {
        Ok(value) => value,
        Err(err) => panic!(
            "sidecar field `{name}` of `{owner_type}` holds an R value that does not convert to `{}`: {err}",
            std::any::type_name::<T>(),
        ),
    }
}

/// Panics unless this is R's main thread. No R API: the message names the
/// field and the owning type.
fn assert_main_thread(name: &str, owner_type: &str) {
    if !crate::is_r_main_thread() {
        panic!(
            "sidecar field `{name}` of `{owner_type}`: its accessors run on R's main thread only; \
             this call came from another thread (a thread the package spawned)",
        );
    }
}

// endregion

// region: The handle's view of the fields

/// A `Sidecar<T>` field, as the handle sees it through the
/// `TypedExternal::__mx_visit_sidecars` hook the derive emits. Every method
/// runs on R's main thread.
#[doc(hidden)]
pub trait SidecarField {
    /// Moves a pending value into slot `index` of `prot`.
    fn __mx_flush(&self, prot: SEXP, index: usize);
    /// Reads slot `index` of `prot` back into the field as its pending value,
    /// unless one is pending already.
    fn __mx_load(&self, prot: SEXP, index: usize);
    /// Drops a pending value, which a write to the slot supersedes.
    fn __mx_discard_pending(&self);
}

impl<T> SidecarField for Sidecar<T> {
    fn __mx_flush(&self, prot: SEXP, index: usize) {
        self.flush_into(prot, index);
    }

    fn __mx_load(&self, prot: SEXP, index: usize) {
        self.load_from(prot, index);
    }

    fn __mx_discard_pending(&self) {
        self.discard_pending();
    }
}

/// Moves every pending value of `value`'s `Sidecar` fields into its slot of
/// `prot`, the protection list of the pointer holding `value`. On R's main
/// thread.
pub(crate) fn flush_sidecars<T: TypedExternal>(value: &T, prot: SEXP) {
    value.__mx_visit_sidecars(&mut |index, _, field| field.__mx_flush(prot, index));
}

/// Reads every slot of `prot`, the protection list of the pointer `value` is
/// leaving, back into its `Sidecar` field as a pending value (unless one is
/// pending already). On R's main thread.
pub(crate) fn load_sidecars<T: TypedExternal>(value: &T, prot: SEXP) {
    value.__mx_visit_sidecars(&mut |index, _, field| field.__mx_load(prot, index));
}

/// Drops every pending value of `value`'s `Sidecar` fields.
pub(crate) fn discard_pending_sidecars<T: TypedExternal>(value: &T) {
    value.__mx_visit_sidecars(&mut |_, _, field| field.__mx_discard_pending());
}

/// Flushes a freshly wrapped value's pending values into its pointer's
/// protection list: the three construction sites and
/// `restore_after_consuming` call this once the `EXTPTRSXP` exists.
///
/// # Safety
///
/// On R's main thread; `any_raw` must own an `OwnerCell<T>`, and `owner` must be
/// the live `EXTPTRSXP` holding it, with a `prot` list built by `ExternalPtr`.
pub(super) unsafe fn init_sidecars<T: TypedExternal>(any_raw: *mut Box<dyn Any>, owner: SEXP) {
    let value = unsafe { &*any_raw }
        .downcast_ref::<super::OwnerCell<T>>()
        .expect("ExternalPtr stores a T at construction")
        .borrow();
    let prot = unsafe { R_ExternalPtrProtected(owner) };
    unsafe { name_slots::<T>(prot) };
    flush_sidecars(&*value, prot);
}

/// Initializes the slots and optional snapshot carrier of a trait-ABI
/// owner using the ordinary protection list layout and visitation hook. The Rust allocation remains erased storage;
/// it must never be wrapped as `ExternalPtr<T>` (which expects `Any` storage).
///
/// # Safety
/// On R's main thread inside an R unwind boundary. `owner` must be the
/// caller-rooted external pointer owning `value`, with its finalizer already
/// registered.
pub(crate) unsafe fn init_erased_sidecars<T: TypedExternal>(value: &T, owner: SEXP) {
    unsafe {
        let type_id = super::type_id_symbol_unchecked::<T>();
        let prot =
            crate::sys::Rf_allocVector_unchecked(SEXPTYPE::VECSXP, super::prot_vec_len::<T>());
        // Attach before the next allocation (the slot names' attribute cell):
        // the owner roots `prot` from here on.
        crate::sys::R_SetExternalPtrProtected_unchecked(owner, prot);
        prot.set_vector_elt_unchecked(PROT_TYPE_ID_INDEX, type_id);
        if T::R_SLOT_COUNT > 0 {
            name_slots::<T>(prot);
            flush_sidecars(value, prot);
        }
        super::snapshot::init_carrier::<T>(owner);
    }
}

/// Copies every `Sidecar` slot of the pointer `source` into the pointer
/// `target`: the two share the R values until one side writes a field.
///
/// # Safety
///
/// On R's main thread; both must be live `EXTPTRSXP`s built by `ExternalPtr`
/// for a `T`. `set_vector_elt` allocates nothing.
pub(super) unsafe fn copy_sidecar_slots<T: TypedExternal>(source: SEXP, target: SEXP) {
    let from = unsafe { R_ExternalPtrProtected(source) };
    let to = unsafe { R_ExternalPtrProtected(target) };
    for index in 0..T::R_SLOT_COUNT {
        let at = prot_index(index);
        to.set_vector_elt(at, from.vector_elt(at));
    }
}

/// Reads `T`'s `Sidecar` field `index` of the object `ptr` holds, after
/// moving the field's pending value into the slot.
///
/// Called by the getters `#[derive(ExternalPtr)]` generates
/// (`T::field(&ptr)`); `field` selects the struct's `Sidecar` field.
///
/// # Panics
///
/// Off R's main thread, naming the field, before touching R; or when the
/// slot does not convert to `T`.
#[doc(hidden)]
pub fn sidecar_get<O, T>(
    ptr: &impl super::SidecarOwner<O>,
    index: usize,
    name: &'static str,
    field: fn(&O) -> &Sidecar<T>,
) -> T
where
    O: TypedExternal,
    T: IntoR + TryFromSexp<Access: crate::from_r::access::RawReadable>,
    <T as TryFromSexp>::Error: fmt::Display,
{
    assert_main_thread(name, O::TYPE_NAME);
    let value = ptr.sidecar_read();
    // SAFETY: on R's main thread; the handle's EXTPTRSXP is live and was
    // built for an `O`.
    let prot = unsafe { R_ExternalPtrProtected(super::ExternalPtrRef::as_sexp(&value)) };
    field(&value).flush_into(prot, index);
    convert_slot::<T>(prot, prot_index(index), name, O::TYPE_NAME)
}

/// Stores `value` in `T`'s `Sidecar` field `index` of the object `ptr` holds,
/// dropping the field's pending value, which this write supersedes. A C null
/// pointer is stored as R's `NULL`, as [`Sidecar::new`] stores it.
///
/// Called by the setters `#[derive(ExternalPtr)]` generates
/// (`T::set_field(&mut ptr, value)`); `field` selects the struct's `Sidecar`
/// field.
///
/// # Panics
///
/// Off R's main thread, naming the field, before touching R.
#[doc(hidden)]
pub fn sidecar_set<O, T>(
    ptr: &mut impl super::SidecarOwnerMut<O>,
    index: usize,
    name: &'static str,
    field: fn(&O) -> &Sidecar<T>,
    value: T,
) where
    O: TypedExternal,
    T: IntoR,
{
    assert_main_thread(name, O::TYPE_NAME);
    let target = ptr.sidecar_write();
    // SAFETY: as in `sidecar_get`. Storing allocates nothing.
    let prot = unsafe { R_ExternalPtrProtected(super::ExternalPtrMut::as_sexp(&target)) };
    field(&target).discard_pending();
    let sexp = value.into_sexp();
    let sexp = if sexp.is_null_ptr() {
        SEXP::nil()
    } else {
        sexp
    };
    prot.set_vector_elt(prot_index(index), sexp);
}

// endregion

// region: Slot names (#2187)

thread_local! {
    /// Each type's slot names, preserved for the session and shared by every
    /// protection list of the type: `""` for the type ID and the user slot,
    /// then the `Sidecar` fields' R names, in slot order.
    static SLOT_NAMES: RefCell<HashMap<TypeId, SEXP>> = RefCell::new(HashMap::new());
}

/// Names `prot`'s slots after `T`'s `Sidecar` fields. A save then keeps the
/// names, so the version that reads it finds each field by name
/// ([`saved_slot`]), whatever fields it added, removed or reordered since.
/// The names vector is the type's own, built once; this allocates only the
/// attribute's cell.
///
/// # Safety
///
/// On R's main thread, with `prot` a rooted protection list built for a `T`.
pub(crate) unsafe fn name_slots<T: TypedExternal>(prot: SEXP) {
    let cached = SLOT_NAMES.with_borrow(|names| names.get(&TypeId::of::<T>()).copied());
    let names = cached.unwrap_or_else(|| {
        // Preserved before it is filled, so the CHARSXPs it receives are
        // reachable as they are made.
        let names =
            unsafe { crate::sys::Rf_allocVector(SEXPTYPE::STRSXP, super::prot_vec_len::<T>()) };
        unsafe { crate::sys::R_PreserveObject(names) };
        for (index, name) in T::__MX_SIDECAR_NAMES.iter().enumerate() {
            names.set_string_elt(prot_index(index), SEXP::charsxp(name));
        }
        SLOT_NAMES.with_borrow_mut(|cache| cache.insert(TypeId::of::<T>(), names));
        names
    });
    prot.set_names(names);
}

/// The position in the saved protection list `prot` of `Sidecar` field
/// `index`, named `name`: found by name when the save carries slot names,
/// else by position (a save by this version made before slots were named).
/// `None` when the save has no slot for the field.
pub(crate) fn saved_slot(prot: SEXP, index: usize, name: &str) -> Option<R_xlen_t> {
    let names = prot.get_attr(SEXP::names_symbol());
    if names.type_of() == SEXPTYPE::STRSXP && names.xlength() == prot.xlength() {
        (PROT_VEC_LEN..names.xlength())
            .find(|&at| crate::list::text_name(names.string_elt(at)) == Some(name))
    } else {
        Some(prot_index(index)).filter(|&at| at < prot.xlength())
    }
}

/// Whether the saved protection list `prot` carries slot names.
pub(crate) fn has_slot_names(prot: SEXP) -> bool {
    let names = prot.get_attr(SEXP::names_symbol());
    names.type_of() == SEXPTYPE::STRSXP && names.xlength() == prot.xlength()
}

/// Raises the classed error for a read of `Sidecar` field `name` that a save
/// of an `O` has no slot for.
fn missing_slot<O: TypedExternal>(name: &str) -> ! {
    RCondition {
        kind: ConditionKind::Error,
        message: format!(
            "the saved `{}` has no `{name}` field: the version that saved it did not have it",
            O::TYPE_NAME
        ),
        class: vec![super::RESTORED_MISSING_SLOT_CLASS.to_owned()],
        data: Some(vec![(
            "field".to_owned(),
            crate::RValue::Character(vec![Some(name.to_owned())]),
        )]),
        ..Default::default()
    }
    .raise()
}

// endregion

// region: The R accessors

/// The protection-list position of `Sidecar` field `index`.
pub(super) fn prot_index(index: usize) -> R_xlen_t {
    let index = R_xlen_t::try_from(index).expect("sidecar index exceeds R_xlen_t::MAX");
    PROT_VEC_LEN + index
}

/// What an R accessor's receiver holds instead of a live `T` (#1920).
#[derive(Clone, Copy)]
enum Refused {
    /// No external pointer at all ([`refuse_no_handle`]).
    NoPointer,
    /// A pointer without an address that `T` did not build.
    NullPointer,
    /// A live pointer to another type.
    OtherType,
}

/// The message of a receiver refusal (#1920): the type's own
/// ([`TypedExternal::FIELD_ERROR_MESSAGE`]), else one naming `receiver`'s R
/// class, which is what the user sees (the field methods dispatched on it),
/// else, for a receiver without a class, one naming the Rust type.
fn refusal_message<T: TypedExternal>(receiver: SEXP, refused: Refused) -> String {
    if let Some(message) = T::FIELD_ERROR_MESSAGE {
        return message.to_owned();
    }
    match (receiver_class(receiver), refused) {
        (Some(class), Refused::NoPointer) => format!("this `{class}` object holds no pointer"),
        (Some(class), Refused::NullPointer) => {
            format!("this `{class}` object holds a null pointer")
        }
        (Some(class), Refused::OtherType) => {
            format!("this `{class}` object holds a pointer of another type")
        }
        (None, Refused::NoPointer) => format!(
            "expected ExternalPtr<{}>, got a non-external-pointer object",
            T::TYPE_NAME
        ),
        (None, Refused::NullPointer) => format!(
            "expected ExternalPtr<{}>, got a null external pointer",
            T::TYPE_NAME
        ),
        (None, Refused::OtherType) => format!("expected ExternalPtr<{}>", T::TYPE_NAME),
    }
}

/// Raises the error for a receiver that carries no external pointer (#1901):
/// [`NO_HANDLE_CLASS`], with the type's field-error classes
/// ([`TypedExternal::FIELD_ERROR_CLASS`], #1899) in front, and for a list or
/// an environment, the shape an earlier release of a package may have
/// written to disk, its restored classes
/// ([`TypedExternal::RESTORED_ERROR_CLASS`]) in front of those: a package
/// refuses such a save as it refuses a restored pointer, with its no-handle
/// message ([`TypedExternal::NO_HANDLE_MESSAGE`], #2218), else its restored
/// message ([`TypedExternal::RESTORED_ERROR_MESSAGE`]), when it sets one.
/// Another receiver (an atomic vector given the class) was never saved, so
/// it gets neither (#1919).
#[cold]
pub(super) fn refuse_no_handle<T: TypedExternal>(receiver: SEXP) -> ! {
    let saved_shape = matches!(receiver.type_of(), SEXPTYPE::VECSXP | SEXPTYPE::ENVSXP);
    let restored = if saved_shape {
        T::RESTORED_ERROR_CLASS
    } else {
        &[]
    };
    let message =
        match saved_no_handle_message(saved_shape, T::NO_HANDLE_MESSAGE, T::RESTORED_ERROR_MESSAGE)
        {
            Some(message) => message.to_owned(),
            None => refusal_message::<T>(receiver, Refused::NoPointer),
        };
    std::panic::panic_any(RCondition {
        kind: ConditionKind::Error,
        message,
        class: no_handle_classes(restored, T::FIELD_ERROR_CLASS),
        ..Default::default()
    })
}

/// The package's message for a receiver that carries no pointer, when it is
/// a list or an environment (`saved_shape`), the shape an earlier release
/// may have saved: the no-handle message, else the restored message. `None`
/// leaves the receiver refusal's own wording ([`refusal_message`]).
fn saved_no_handle_message(
    saved_shape: bool,
    no_handle: Option<&'static str>,
    restored: Option<&'static str>,
) -> Option<&'static str> {
    saved_shape.then(|| no_handle.or(restored)).flatten()
}

/// The classes of [`refuse_no_handle`]: `restored`, then `field_error`, then
/// [`NO_HANDLE_CLASS`], each class once at its last place. The two lists
/// usually end in the package's one parent class (`["pkg_saved",
/// "pkg_error"]` and `["pkg_field", "pkg_error"]`), which then follows both
/// specific classes, as a class vector goes from specific to general.
fn no_handle_classes(restored: &[&str], field_error: &[&str]) -> Vec<String> {
    let all: Vec<&str> = restored
        .iter()
        .chain(field_error)
        .chain(&[NO_HANDLE_CLASS])
        .copied()
        .collect();
    all.iter()
        .enumerate()
        .filter(|&(i, c)| !all[i + 1..].contains(c))
        .map(|(_, c)| (*c).to_owned())
        .collect()
}

/// Raises the error for a receiver whose pointer is not a `T` (a pointer of
/// another type, or one without an address that `T` did not build), worded
/// by [`refusal_message`], with the type's field-error classes
/// ([`TypedExternal::FIELD_ERROR_CLASS`], #1899) in front. A type without
/// them gets the plain panic.
#[cold]
fn refuse_other_type<T: TypedExternal>(receiver: SEXP, refused: Refused) -> ! {
    let message = refusal_message::<T>(receiver, refused);
    if T::FIELD_ERROR_CLASS.is_empty() {
        panic!("{message}");
    }
    std::panic::panic_any(RCondition {
        kind: ConditionKind::Error,
        message,
        class: T::FIELD_ERROR_CLASS
            .iter()
            .map(|c| (*c).to_owned())
            .collect(),
        ..Default::default()
    })
}

/// Reads the `require_live` flag the R accessors' `.Call()`s pass: `TRUE`
/// from the `$` / `[[` / `$<-` / `[[<-` field methods, which refuse a
/// restored pointer, `FALSE` from the standalone accessors, the R6 bindings
/// and the S7 properties, which read a save (#1891). Anything but `TRUE`
/// reads as `false`.
#[doc(hidden)]
pub fn sidecar_require_live(flag: SEXP) -> bool {
    flag.as_logical() == Some(true)
}

/// A field accessor's resolved pointer. A class binding can return a fresh
/// pointer on each read. Keep that specific result alive for this operation.
#[doc(hidden)]
pub struct SidecarReceiver<T> {
    receiver: SEXP,
    pointer: SEXP,
    _root: Option<super::PoolRoot>,
    _type: PhantomData<T>,
}

impl<T: TypedExternal> SidecarReceiver<T> {
    /// Resolve once, returning `None` if this receiver has no pointer.
    ///
    /// # Safety
    ///
    /// On R's main thread with `receiver` rooted for the accessor's lifetime.
    pub unsafe fn try_resolve(receiver: SEXP) -> Option<Self> {
        let pointer = if receiver.type_of() == SEXPTYPE::EXTPTRSXP {
            receiver
        } else {
            unsafe { unwrap_class_handle(receiver) }?
        };
        let root = (pointer != receiver).then(|| unsafe { super::PoolRoot::new(pointer) });
        Some(Self {
            receiver,
            pointer,
            _root: root,
            _type: PhantomData,
        })
    }

    /// Resolve once, raising the type's field error if the pointer is missing.
    ///
    /// # Safety
    ///
    /// As [`Self::try_resolve`].
    pub unsafe fn resolve(receiver: SEXP) -> Self {
        unsafe { Self::try_resolve(receiver) }.unwrap_or_else(|| refuse_no_handle::<T>(receiver))
    }

    /// Attach a saved value if possible. Completion only needs a live address.
    pub fn is_live(&self) -> bool {
        !unsafe { R_ExternalPtrAddr(self.pointer) }.is_null()
            || matches!(
                unsafe { super::snapshot::attach::<T>(self.pointer) },
                super::snapshot::Attach::Attached
            )
    }

    /// Validate the stored type and protection-list shape. A saved pointer can
    /// retain named slots even if it has no live Rust value.
    fn checked_prot(&self, require_live: bool) -> (SEXP, Option<&super::OwnerCell<T>>) {
        let receiver = self.receiver;
        let x = self.pointer;
        let mut any_raw = unsafe { R_ExternalPtrAddr(x) }.cast::<Box<dyn Any>>();
        // A serde type's saved value comes back at any reader (#2186). A save
        // that could not be decoded reads as a restored pointer, and a refusal
        // below names the decoding error.
        if any_raw.is_null()
            && matches!(
                unsafe { super::snapshot::attach::<T>(x) },
                super::snapshot::Attach::Attached
            )
        {
            any_raw = unsafe { R_ExternalPtrAddr(x) }.cast::<Box<dyn Any>>();
        }
        // Read after attaching, which gives the pointer a new list.
        let prot = unsafe { R_ExternalPtrProtected(x) };
        let live = if any_raw.is_null() {
            // A save by this version of `T`'s crate, in any module (#2186); the
            // check compares names and allocates nothing.
            if require_live
                || unsafe { super::classify_null_address::<T>(x) } != super::NullAddress::Restored
            {
                // A save by this version (`require_live`) or by another version
                // raises its own error here.
                unsafe { refuse_restored::<T>(x, receiver) };
                refuse_other_type::<T>(receiver, Refused::NullPointer);
            }
            None
        } else {
            if unsafe { super::stored_type_id_symbol(x) }.is_none() {
                refuse_other_type::<T>(receiver, Refused::OtherType);
            }
            match unsafe { &*any_raw }.downcast_ref::<super::OwnerCell<T>>() {
                Some(cell) => Some(cell),
                None => refuse_other_type::<T>(receiver, Refused::OtherType),
            }
        };
        // A save read by name may hold fewer slots than the type has fields:
        // its reads look the field up ([`saved_slot`]).
        if (live.is_some() || !has_slot_names(prot))
            && !usize::try_from(prot_index(T::R_SLOT_COUNT)).is_ok_and(|len| len <= prot.len())
        {
            panic!(
                "ExternalPtr<{}> has no sidecar slots: its protection list was not built by `ExternalPtr`",
                T::TYPE_NAME
            );
        }
        (prot, live)
    }

    /// Borrow the live value for a computed or converted field getter.
    pub fn borrow(&self) -> Ref<'_, T> {
        self.checked_prot(true)
            .1
            .expect("a live receiver was required")
            .borrow()
    }

    /// Borrow the live value for a converted field setter.
    pub fn borrow_mut(&self) -> RefMut<'_, T> {
        self.checked_prot(true)
            .1
            .expect("a live receiver was required")
            .borrow_mut()
    }

    /// Report receiver and borrow errors before converting a setter's value.
    pub fn check_write(&self, require_live: bool) {
        if let (_, Some(cell)) = self.checked_prot(require_live) {
            drop(super::borrow_value_mut(&cell.value));
        }
    }

    /// Read the live or saved slot, flushing any pending value first.
    pub fn get<V>(&self, index: usize, require_live: bool, field: fn(&T) -> &Sidecar<V>) -> SEXP {
        assert!(index < T::R_SLOT_COUNT, "sidecar index out of bounds");
        let (prot, live) = self.checked_prot(require_live);
        let Some(cell) = live else {
            // A restored pointer: the slot of the field's name (#2187).
            let name = T::__MX_SIDECAR_NAMES[index];
            return match saved_slot(prot, index, name) {
                Some(at) => prot.vector_elt(at),
                None => missing_slot::<T>(name),
            };
        };
        field(&cell.borrow()).flush_into(prot, index);
        prot.vector_elt(prot_index(index))
    }

    /// The S3 `as.list` reader when every exposed field is a sidecar. The
    /// derive supplies the public slot indices in declaration order. The
    /// caller attaches its existing field names after checking for errors.
    pub fn get_all(&self, indices: &[usize]) -> SEXP {
        let n = R_xlen_t::try_from(indices.len()).expect("too many sidecar fields");
        // SAFETY: resolve requires the main thread and a rooted receiver.
        // Allocate before borrowing. The output needs just one protect entry,
        // and the live pointer owns every slot, including pending replacements
        // once they have been flushed.
        let out = unsafe { crate::gc_protect::OwnedProtect::new(SEXP::alloc_list(n)) };
        let (prot, live) = self.checked_prot(true);
        let value = live.expect("a live receiver was required").borrow();
        flush_sidecars(&*value, prot);
        for (at, &index) in (0..n).zip(indices) {
            assert!(index < T::R_SLOT_COUNT, "sidecar index out of bounds");
            let field = prot.vector_elt(prot_index(index));
            // Preserve the per-field transport guard for a stored condition.
            // A user object with the class alone is an ordinary field value.
            if field.inherits_class(c"rust_condition_value") {
                let marker = field.get_attr(crate::cached_class::rust_condition_attr_symbol());
                if marker.is_logical() && marker.xlength() == 1 && marker.logical_elt(0) == 1 {
                    return field;
                }
            }
            out.set_vector_elt(at, field);
        }
        *out
    }

    /// Write to the same resolved receiver that was checked before conversion.
    /// Recheck its current storage in case the conversion reentered R.
    ///
    /// # Safety
    ///
    /// `value` must be a rooted SEXP of the field's declared input type.
    pub unsafe fn set(&self, index: usize, value: SEXP, require_live: bool) {
        assert!(index < T::R_SLOT_COUNT, "sidecar index out of bounds");
        let (prot, live) = self.checked_prot(require_live);
        let Some(cell) = live else {
            // A restored pointer: the slot of the field's name (#2187).
            let name = T::__MX_SIDECAR_NAMES[index];
            match saved_slot(prot, index, name) {
                Some(at) => prot.set_vector_elt(at, value),
                None => missing_slot::<T>(name),
            }
            return;
        };
        cell.borrow_mut().__mx_visit_sidecars(&mut |i, _, field| {
            if i == index {
                field.__mx_discard_pending();
            }
        });
        prot.set_vector_elt(prot_index(index), value);
    }
}

/// Whether an R receiver has a live Rust value, for field methods and completion.
///
/// # Safety
///
/// On R's main thread with `x` rooted throughout the call.
#[doc(hidden)]
pub unsafe fn sidecar_r_live<T: TypedExternal>(x: SEXP, raise: bool) -> bool {
    if raise {
        unsafe { SidecarReceiver::<T>::resolve(x) }.checked_prot(true);
        true
    } else {
        unsafe { SidecarReceiver::<T>::try_resolve(x) }.is_some_and(|owner| owner.is_live())
    }
}

// endregion

// region: S3 field lookup

/// One public field in declaration order. Both the S3 reader and the
/// standalone accessor call the same getter under their own unwind boundary.
#[doc(hidden)]
pub struct SidecarReader {
    pub name: &'static str,
    pub get: unsafe fn(SEXP, bool) -> SEXP,
}

/// A fallback can succeed with R's `NULL`, distinct from an unknown name.
#[doc(hidden)]
pub type SidecarFallback<T> = fn(&T, &str) -> Option<SEXP>;

/// The derive supplies one table for the concrete type. The impl block that
/// defines the fallback shadows the default with its own inherent constant.
#[doc(hidden)]
pub trait SidecarFields: TypedExternal + Sized {
    const READERS: &'static [SidecarReader];
    /// # Safety
    /// The replacement is rooted for the entire transaction on R's thread.
    unsafe fn prepare_update(k: usize, value: SEXP) -> Result<FieldUpdate<Self>, FieldRejection>;
    const EVERY_READ: bool;
    const NO_FIELD_HINT: Option<&'static str> = None;
    const __MX_FIELD_FALLBACK: Option<SidecarFallback<Self>> = None;
}

/// A validated field update. A swap leaves the previous Rust value in the
/// closure until all changes are installed and the owner borrow has ended.
#[doc(hidden)]
pub enum FieldUpdate<T> {
    Slot(usize, SEXP),
    Swap(Box<dyn FnMut(&mut T)>),
}

/// Why the derive could not stage one replacement.
#[doc(hidden)]
pub enum FieldRejection {
    Conversion(&'static str),
    ReadOnly(&'static str),
}

/// One row per rejected replacement, in subscript order. Keep the display
/// message independent of the data R callers inspect.
struct AssignmentProblem {
    field: Option<String>,
    reason: &'static str,
    expected: String,
    actual: String,
    message: String,
}

fn assignment_error<T: TypedExternal>(problems: Vec<AssignmentProblem>) -> SEXP {
    let mut fields = Vec::new();
    let mut reasons = Vec::new();
    let mut expected = Vec::new();
    let mut actual = Vec::new();
    let mut messages = Vec::new();
    for problem in problems {
        fields.push(problem.field);
        reasons.push(problem.reason);
        expected.push(problem.expected);
        actual.push(problem.actual);
        messages.push(problem.message);
    }
    field_error_with_data::<T>(
        &messages.join("; "),
        "miniextendr_field_assignment",
        Some(vec![
            ("fields".into(), crate::RValue::Character(fields)),
            ("reason".into(), reasons.into()),
            ("expected".into(), expected.into()),
            ("actual".into(), actual.into()),
        ]),
    )
}

/// Convert every replacement before acquiring the exclusive write borrow.
/// No getter, user conversion, or destructor runs between the writes.
///
/// # Safety
/// In a guarded entry on R's thread, with all three inputs rooted.
#[doc(hidden)]
pub unsafe fn assign_s3_fields<T: SidecarFields>(x: SEXP, index: SEXP, values: SEXP) -> SEXP {
    let owner = unsafe { SidecarReceiver::<T>::resolve(x) };
    owner.check_write(true);
    let n = index.xlength();
    if !index.is_integer() || values.type_of() != SEXPTYPE::VECSXP || n != values.xlength() {
        return assignment_error::<T>(vec![AssignmentProblem {
            field: None,
            reason: "shape",
            expected: format!("list of length {n}"),
            actual: if values.type_of() == SEXPTYPE::VECSXP {
                format!("list of length {}", values.xlength())
            } else {
                values.type_of().type_name().into()
            },
            message: "supply a list with one replacement per selected field".into(),
        }]);
    }
    // Even an ALTREP list can synthesize a fresh value on every access.
    let roots = unsafe { crate::gc_protect::OwnedProtect::new(SEXP::alloc_list(n)) };
    let mut seen = vec![false; T::READERS.len()];
    let mut updates = Vec::new();
    let mut errors = Vec::new();
    for i in 0..n {
        let value = values.vector_elt(i);
        roots.set_vector_elt(i, value);
        let position = usize::try_from(index.integer_elt(i))
            .ok()
            .and_then(|k| k.checked_sub(1));
        let Some(k) = position.filter(|k| *k < T::READERS.len()) else {
            let names = index.get_names();
            errors.push(AssignmentProblem {
                field: if names.is_nil() {
                    None
                } else {
                    names.string_elt_str(i).map(str::to_owned)
                },
                reason: "unknown",
                expected: "known field".into(),
                actual: value.type_of().type_name().into(),
                message: format!("replacement {}: unknown or missing field", i + 1),
            });
            continue;
        };
        let name = T::READERS[k].name;
        let (reason, expected, message) = if std::mem::replace(&mut seen[k], true) {
            (
                "duplicate",
                "unique field",
                format!("`{name}` is selected twice"),
            )
        } else {
            match unsafe { T::prepare_update(k, value) } {
                Ok(change) => {
                    updates.push(change);
                    continue;
                }
                Err(FieldRejection::ReadOnly(why)) => {
                    ("read_only", "writable field", format!("`{name}`: {why}"))
                }
                Err(FieldRejection::Conversion(ty)) => (
                    "conversion",
                    ty,
                    format!("`{name}`: cannot convert to {ty}"),
                ),
            }
        };
        errors.push(AssignmentProblem {
            field: Some(name.into()),
            reason,
            expected: expected.into(),
            actual: value.type_of().type_name().into(),
            message,
        });
    }
    if !errors.is_empty() {
        return assignment_error::<T>(errors);
    }
    // Conversion can re-enter R. Resolve the current storage again.
    let (prot, live) = owner.checked_prot(true);
    let mut data = live.expect("a live receiver was required").borrow_mut();
    for change in &mut updates {
        match change {
            FieldUpdate::Slot(slot, value) => {
                data.__mx_visit_sidecars(&mut |i, _, field| {
                    if i == *slot {
                        field.__mx_discard_pending();
                    }
                });
                prot.set_vector_elt(prot_index(*slot), *value);
            }
            FieldUpdate::Swap(swap) => swap(&mut data),
        }
    }
    x
}

/// A non-NULL index contains sorted, distinct, one-based positions. R
/// restores order, repetitions and missing elements from this compact list.
///
/// # Safety
/// Called inside a guarded entry with `x` and `index` rooted by R.
#[doc(hidden)]
pub unsafe fn project_s3_fields<T: SidecarFields>(x: SEXP, index: SEXP) -> SEXP {
    let fields = T::READERS;
    let all = index.is_nil();
    let n = if all {
        R_xlen_t::try_from(fields.len()).expect("too many fields")
    } else {
        assert!(index.is_integer(), "expected field positions");
        index.xlength()
    };
    // Root each result in the output before another getter or a lazy marker
    // can allocate. No owner borrow spans a user callback.
    let out = unsafe { crate::gc_protect::OwnedProtect::new(SEXP::alloc_list(n)) };
    for at in 0..n {
        let k = if all {
            usize::try_from(at).unwrap()
        } else {
            usize::try_from(index.integer_elt(at))
                .unwrap()
                .checked_sub(1)
                .expect("one-based field position")
        };
        let value = unsafe { (fields[k].get)(x, true) };
        out.set_vector_elt(at, value);
        if crate::error_value::is_condition_candidate(value)
            && crate::error_value::has_condition_marker(value)
        {
            return value;
        }
    }
    *out
}

/// Lookup errors historically come from `errorCondition()` in R. Preserve
/// its exact classes, fields and call, distinct from a getter's Rust errors.
fn field_error<T: TypedExternal>(message: &str, class: &str) -> SEXP {
    field_error_with_data::<T>(message, class, None)
}

fn field_error_with_data<T: TypedExternal>(
    message: &str,
    class: &str,
    data: Option<crate::condition::ConditionData>,
) -> SEXP {
    let classes: Vec<_> = T::FIELD_ERROR_CLASS
        .iter()
        .copied()
        .chain([class])
        .map(str::to_owned)
        .collect();
    // SAFETY: called inside the reader's guarded entry on R's main thread.
    unsafe {
        crate::error_value::make_rust_condition_value_with_data(
            message,
            crate::error_value::kind::FIELD_ERROR,
            &classes,
            None,
            data,
            crate::condition::ConditionCall::Inherit,
            None,
        )
    }
}

/// Resolve an S3 pointer read. A list or environment never reaches this
/// entry: its own elements have R indexing semantics. The index is still a
/// promise in the method frame, so a saved pointer can refuse it first.
///
/// # Safety
/// Called in a guarded `.Call` with `x`, `frame` and `index` rooted by R.
#[doc(hidden)]
pub unsafe fn read_s3_field<T: SidecarFields>(
    x: SEXP,
    frame: SEXP,
    index: SEXP,
    class: SEXP,
    list: SEXP,
    fallback: Option<SidecarFallback<T>>,
) -> SEXP {
    if T::EVERY_READ {
        unsafe { sidecar_r_live::<T>(x, true) };
    }
    assert!(frame.is_environment(), "expected the field method's frame");
    // Do not borrow the owner across evaluation: the index can call R and
    // replace or mutate the value. The selected getter checks it again.
    let key = unsafe {
        crate::gc_protect::OwnedProtect::new(crate::unwind_protect::eval_unwinding(index, frame))
    };
    let key = key.get();
    let fields = T::READERS;
    let list = list.as_logical() == Some(true);
    let class = || {
        assert!(
            class.is_character() && class.len() == 1,
            "expected an R class name"
        );
        class
            .string_elt_str(0)
            .expect("the field reader supplies its R class")
    };
    let invalid = || {
        let class = class();
        let whole = if list { "" } else { "whole-number " };
        field_error::<T>(
            &format!("`[[` on a `{class}` object takes one field name or one {whole}position"),
            "notSubsettableError",
        )
    };
    let missing = || if list { SEXP::nil() } else { invalid() };
    let reader = match key.type_of() {
        SEXPTYPE::STRSXP if key.len() == 1 => {
            let Some(name) = key.string_elt_str(0) else {
                return missing();
            };
            let Some(reader) = fields.iter().find(|field| field.name == name) else {
                if let Some(get) = fallback {
                    let owner = unsafe { SidecarReceiver::<T>::resolve(x) };
                    if let Some(value) = get(&owner.borrow(), name) {
                        return value;
                    }
                }
                if list {
                    return SEXP::nil();
                }
                let class = class();
                let names = fields
                    .iter()
                    .map(|field| field.name)
                    .collect::<Vec<_>>()
                    .join("`, `");
                let mut message =
                    format!("`{name}` is not a field of `{class}`; its fields are `{names}`");
                if let Some(hint) = T::NO_FIELD_HINT {
                    message.push_str(". ");
                    message.push_str(&hint.replace("%s", name));
                }
                return field_error::<T>(&message, "miniextendr_no_field");
            };
            reader
        }
        SEXPTYPE::INTSXP | SEXPTYPE::REALSXP | SEXPTYPE::LGLSXP if key.len() == 1 => {
            let pos = if key.is_real() {
                key.real_elt(0)
            } else {
                let value = if key.is_logical() {
                    if !list {
                        return invalid();
                    }
                    key.logical_elt(0)
                } else {
                    key.integer_elt(0)
                };
                if value == i32::MIN {
                    return missing();
                }
                f64::from(value)
            };
            if pos.is_nan() {
                return missing();
            }
            let k = pos.trunc();
            if !list && k != pos {
                return invalid();
            }
            // R positions start at one. Reject zero, infinities and out-of-range
            // positions before indexing the table, including on wasm32.
            let Some(field) = crate::TryCoerce::<usize>::try_coerce(k)
                .ok()
                .and_then(|pos| pos.checked_sub(1))
                .and_then(|index| fields.get(index))
            else {
                return field_error::<T>("subscript out of bounds", "subscriptOutOfBoundsError");
            };
            field
        }
        _ => return invalid(),
    };
    unsafe { (reader.get)(x, true) }
}

// endregion

#[cfg(test)]
mod tests;
