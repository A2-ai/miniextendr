//! Scoped field reads and copy-before-write ALTREP snapshots.

use super::{ExternalPtr, IntoExternalPtr, TypedExternal};
use crate::altrep_data::{AltrepElement, AltrepFamily, AltrepSlice, SliceValues, with_data_borrow};
use crate::{Altrep, IntoR, SEXP};
use std::cell::{OnceCell, Ref, RefCell, RefMut};
use std::rc::{Rc, Weak};

/// A read-only handle to the current field of an external pointer.
///
/// The handle owns a root, not a reference into the allocation. Each `with`
/// checks the current owner and takes a fresh shared borrow. Like other opaque
/// external pointers the handle is session-local, not restored by `readRDS`.
/// Use [`SliceView`] instead for a vector whose values must stay fixed.
pub struct Projection<O: TypedExternal, F: ?Sized + 'static> {
    owner: ExternalPtr<O>,
    project: fn(&O) -> &F,
}

impl<O: TypedExternal, F: ?Sized + 'static> Projection<O, F> {
    /// Keep the owner alive and remember how to find its field.
    pub fn new(owner: ExternalPtr<O>, project: fn(&O) -> &F) -> Self {
        // SAFETY: an unsafe borrowed handle must still be live when given to
        // this constructor. Promote it before retaining it across R calls.
        let owner = if owner.root.is_some() {
            owner
        } else {
            unsafe { owner.rooted() }
        };
        Self { owner, project }
    }

    /// Read the field under the owner's normal borrow checks. The result
    /// cannot carry a reference borrowed from this call.
    ///
    /// ```compile_fail
    /// use miniextendr_api::{Projection, TypedExternal};
    /// fn escape<O: TypedExternal>(p: &Projection<O, String>) -> &str {
    ///     p.with(|s| s.as_str())
    /// }
    /// ```
    pub fn with<R>(&self, read: impl FnOnce(&F) -> R) -> R {
        with_data_borrow(self.owner.borrow(), |owner| read((self.project)(owner)))
    }
}

impl<O: TypedExternal, F: ?Sized + 'static> TypedExternal for Projection<O, F> {
    const TYPE_NAME: &'static str = "Projection";
    const TYPE_NAME_CSTR: &'static [u8] = b"Projection\0";
    const TYPE_ID_CSTR: &'static [u8] = b"miniextendr_api::Projection\0";
}
// A missing IntoR impl elsewhere should not suggest this specialized handle.
#[diagnostic::do_not_recommend]
impl<O: TypedExternal, F: ?Sized + 'static> IntoExternalPtr for Projection<O, F> {}

impl<O: TypedExternal> ExternalPtr<O> {
    /// A read-only handle that follows the current field, even after replacement.
    pub fn project<F: ?Sized + 'static>(&self, field: fn(&O) -> &F) -> Projection<O, F> {
        Projection::new(self.same_object(), field)
    }

    /// An independent R vector. The slice is not copied at construction.
    pub fn slice_view<T: AltrepElement>(&self, field: fn(&O) -> &[T]) -> SliceView<O, T> {
        SliceView::new(self.same_object(), field)
    }
}

// region: Snapshot subscribers

trait BeforeWrite<O> {
    fn detach(&self, owner: &O);
}

type Views<O> = RefCell<Vec<Weak<dyn BeforeWrite<O>>>>;

/// The ordinary external pointer's erased allocation. No global address
/// registry: the subscriptions have exactly the lifetime of this value.
pub(super) struct OwnerCell<O> {
    pub(super) value: RefCell<O>,
    views: OnceCell<Box<Views<O>>>,
}

impl<O> OwnerCell<O> {
    pub(super) fn new(value: O) -> Self {
        Self {
            value: RefCell::new(value),
            views: OnceCell::new(),
        }
    }

    pub(super) fn borrow(&self) -> Ref<'_, O> {
        super::borrow_value(&self.value)
    }

    fn subscribe(&self, view: Weak<dyn BeforeWrite<O>>) {
        // An outstanding writer must finish before another view can attach.
        let _read = self.borrow();
        let mut views = self.views.get_or_init(Box::default).borrow_mut();
        if views.len() == views.capacity() {
            views.retain(|v| v.strong_count() != 0);
        }
        views.push(view);
    }

    pub(super) fn borrow_mut(&self) -> RefMut<'_, O> {
        let guard = super::borrow_value_mut(&self.value);
        let Some(views) = self.views.get() else {
            return guard;
        };
        let views = views.borrow_mut();
        if views.is_empty() {
            return guard;
        }
        // This guard excludes reads, registration, and other writers. Don't
        // drain the list until every copy succeeds: a panic must be retryable.
        // Release both borrows on R exits as well as Rust panics.
        with_data_borrow((Some(guard), views), |(value, views)| {
            let guard = value.as_ref().expect("the guard is taken after the copies");
            for view in views.iter().filter_map(Weak::upgrade) {
                view.detach(guard);
            }
            views.clear();
            value.take().expect("this closure takes the guard once")
        })
    }
}

fn freeze<T: AltrepElement>(values: &[T]) -> Box<[<T::Family as AltrepFamily>::Owned]> {
    values
        .iter()
        .map(|v| T::Family::freeze(v.altrep_value()))
        .collect()
}

struct Source<O: TypedExternal, T: AltrepElement> {
    projection: RefCell<Option<Projection<O, [T]>>>,
    frozen: OnceCell<Box<[<T::Family as AltrepFamily>::Owned]>>,
}

impl<O: TypedExternal, T: AltrepElement> BeforeWrite<O> for Source<O, T> {
    fn detach(&self, owner: &O) {
        // `take` below ran only after an earlier detach froze the slice.
        let project = self.projection.borrow().as_ref().map(|p| p.project);
        if let Some(project) = project {
            self.frozen.get_or_init(|| freeze(project(owner)));
            self.projection.borrow_mut().take();
        }
    }
}

// endregion

/// An ALTREP snapshot of a slice field in an existing external pointer.
///
/// Use a direct, stable field projection. Change its contents only through
/// checked exclusive access to the owner, not through interior mutability or
/// raw pointers. The first exclusive borrow copies the old slice for each
/// surviving view before any change, including replacement or consumption.
/// R pointers and writes always use private R storage. R saves plain values.
pub struct SliceView<O: TypedExternal, T: AltrepElement>(Rc<Source<O, T>>);

impl<O: TypedExternal, T: AltrepElement> SliceView<O, T> {
    /// Register a lazy snapshot without copying the elements or holding a
    /// borrow across calls. `project` must select the same field on each read.
    pub fn new(owner: ExternalPtr<O>, project: fn(&O) -> &[T]) -> Self {
        let source = Rc::new(Source {
            projection: RefCell::new(Some(Projection::new(owner, project))),
            frozen: OnceCell::new(),
        });
        let weak: Weak<dyn BeforeWrite<O>> = Rc::downgrade(&source) as Weak<dyn BeforeWrite<O>>;
        source
            .projection
            .borrow()
            .as_ref()
            .expect("the source was made with its projection")
            .owner
            .value_cell()
            .subscribe(weak);
        Self(source)
    }

    fn read<R>(&self, read: impl FnOnce(&[T]) -> R) -> R {
        with_data_borrow(self.0.projection.borrow(), |projection| {
            projection
                .as_ref()
                .expect("a view without a frozen copy keeps its projection")
                .with(read)
        })
    }
}

impl<O: TypedExternal, T: AltrepElement> TypedExternal for SliceView<O, T> {
    const TYPE_NAME: &'static str = "SliceView";
    const TYPE_NAME_CSTR: &'static [u8] = b"SliceView\0";
    const TYPE_ID_CSTR: &'static [u8] = b"miniextendr_api::SliceView\0";
}

impl<O: TypedExternal, T: AltrepElement> AltrepSlice for SliceView<O, T> {
    type Element = T;
    const SNAPSHOT: bool = true;

    fn with_slice<R>(&self, read: impl FnOnce(SliceValues<'_, T>) -> R) -> R {
        match self.0.frozen.get() {
            Some(values) => read(SliceValues::Frozen(values)),
            None => self.read(|values| read(SliceValues::Field(values))),
        }
    }

    fn source_slice(&self) -> Option<&[T]> {
        // Never allow an address or unguarded reference into the producer.
        None
    }

    fn altrep_slice(&self) -> SliceValues<'_, T> {
        // Only a Rust caller requesting an unscoped reference (e.g. &str)
        // needs to freeze a live view. R callbacks use `with_slice` instead.
        SliceValues::Frozen(self.0.frozen.get_or_init(|| self.read(freeze)))
    }

    fn altrep_slice_mut(&mut self) -> Option<&mut [T]> {
        None
    }
}

impl<O: TypedExternal, T: AltrepElement> crate::altrep::RegisterAltrep for SliceView<O, T> {
    fn get_or_init_class() -> crate::sys::altrep::R_altrep_class_t {
        crate::altrep::generic_altrep_class::<Self>(|| std::any::type_name::<Self>().to_owned())
    }

    unsafe fn init_attributes(x: SEXP) {
        unsafe { crate::altrep_data::set_slice_altrep_attributes::<Self>(x) };
    }
}

impl<O: TypedExternal, T: AltrepElement> IntoR for SliceView<O, T> {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Altrep(self).try_into_sexp()
    }
}
