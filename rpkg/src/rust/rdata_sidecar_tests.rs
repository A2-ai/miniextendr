//! Tests for RSidecar and `#[r_data]` functionality.
//!
//! This module tests the R-side sidecar accessor generation with different
//! class systems, and the typed `Sidecar<T>` fields whose values live in the
//! external pointer's protection list (#1846, #1855), read and written
//! through the `ExternalPtr` handle (#1856); `Computed` fields, per-field R
//! names and the package's restored classes (#1883, #1891).

use miniextendr_api::externalptr::{Computed, ErasedExternalPtr, ExternalPtr, RSidecar, Sidecar};
use miniextendr_api::into_r::IntoR;
use miniextendr_api::list::IntoList;
use miniextendr_api::miniextendr;
use miniextendr_api::prelude::SEXP;
use miniextendr_api::{ExternalPtrMut, ExternalPtrRef, List, SEXPTYPE, SexpExt, TryFromSexp};

// region: Env (default) - standalone functions: Type_get_field(), Type_set_field()

/// Demonstrates env class system (default).
/// Generates: SidecarEnv_get_count(), SidecarEnv_set_count(), etc.
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(env)]
pub struct SidecarEnv {
    /// Regular Rust field (not exposed to R) - intentionally unused to demonstrate
    /// that non-`#[r_data]` fields are private to Rust.
    _internal_value: i32,

    /// Selector - enables R accessors
    #[r_data]
    _r: RSidecar,

    /// Zero-overhead scalar: i32
    #[r_data]
    pub count: i32,

    /// Zero-overhead scalar: f64
    #[r_data(setter = "visible")]
    pub score: f64,

    /// Zero-overhead scalar: bool
    #[r_data(setter = "invisible")]
    pub flag: bool,

    /// Conversion type: String
    #[r_data]
    pub name: String,

    /// Any R value, kept unconverted in the external pointer's protection list
    #[r_data]
    pub raw_slot: Sidecar<SEXP>,
}

/// Env class registration for SidecarEnv: with `env(r_data_accessors)`,
/// `obj$count` / `obj[["count"]]` read a field and `obj$count <- value`
/// writes it, next to the methods `obj$method()` reaches.
#[miniextendr(env(r_data_accessors))]
impl SidecarEnv {
    /// Create a SidecarEnv with a `NULL` `raw_slot`.
    /// @param count Integer sidecar field.
    /// @param score Numeric sidecar field.
    /// @param flag Logical sidecar field.
    /// @param name Character sidecar field.
    pub fn new(count: i32, score: f64, flag: bool, name: String) -> Self {
        SidecarEnv {
            _internal_value: 999,
            _r: RSidecar,
            count,
            score,
            flag,
            name,
            raw_slot: Sidecar::new(SEXP::nil()),
        }
    }

    /// Doubles `count` (a method next to the fields).
    pub fn double_count(&mut self) {
        self.count *= 2;
    }

    /// Calls `f()` while this method holds the object mutably, then adds 1 to
    /// `count` and returns it. A callback that reads, writes or calls a method
    /// of the same object gets a `miniextendr_borrow_conflict` error (#1965).
    /// @param f An R function of no arguments.
    pub fn bump_around(&mut self, f: SEXP) -> i32 {
        call_back(f);
        self.count += 1;
        self.count
    }

    /// Calls `f()` while this method holds the object shared, then returns
    /// `count`. A callback may read the object but not write it (#1965).
    /// @param f An R function of no arguments.
    pub fn read_around(&self, f: SEXP) -> i32 {
        let count = self.count;
        call_back(f);
        assert_eq!(self.count, count);
        count
    }
}

/// Evaluates the R function `f` with no arguments. An R error unwinds through
/// the calling method's Rust frames, which drops its borrow, and reaches the
/// caller's `tryCatch()` as raised. (A bare `Rf_eval` would jump over the
/// borrow and leave the object borrowed.)
fn call_back(f: SEXP) {
    use miniextendr_api::expression::RCall;
    unsafe {
        RCall::from_sexp(f).eval_with_handlers(miniextendr_api::sys::R_GlobalEnv);
    }
}

/// Test creating a SidecarEnv with all sidecar field types.
/// @param count Integer sidecar field.
/// @param score Numeric sidecar field.
/// @param flag Logical sidecar field.
/// @param name Character sidecar field.
#[miniextendr]
pub fn rdata_sidecar_env_new(
    count: i32,
    score: f64,
    flag: bool,
    name: String,
) -> ExternalPtr<SidecarEnv> {
    ExternalPtr::new(SidecarEnv::new(count, score, flag, name))
}

/// Calls `f()` while this function holds `obj` as a `&mut` argument, then
/// adds 1 to `count` and returns it. A callback that reaches `obj` gets a
/// `miniextendr_borrow_conflict` error (#2092).
/// @param obj A `SidecarEnv`.
/// @param f An R function of no arguments.
#[miniextendr(noexport)]
pub fn sidecar_env_bump_arg(obj: &mut SidecarEnv, f: SEXP) -> i32 {
    call_back(f);
    obj.count += 1;
    obj.count
}

/// Calls `f()` while this function holds `obj` shared, then returns `count`.
/// A callback may read `obj` but not write it (#2092).
/// @param obj A `SidecarEnv`.
/// @param f An R function of no arguments.
#[miniextendr(noexport)]
pub fn sidecar_env_read_arg(obj: &SidecarEnv, f: SEXP) -> i32 {
    let count = obj.count;
    call_back(f);
    assert_eq!(obj.count, count);
    count
}

/// Adds `b`'s `count` to `a`'s and returns it: one object for both is a
/// `miniextendr_borrow_conflict` error (#2092).
/// @param a,b Two `SidecarEnv`s.
#[miniextendr(noexport)]
pub fn sidecar_env_pair(a: &mut SidecarEnv, b: &SidecarEnv) -> i32 {
    a.count += b.count;
    a.count
}

/// [`sidecar_env_pair`] with the `&mut` argument second.
/// @param a,b Two `SidecarEnv`s.
#[miniextendr(noexport)]
pub fn sidecar_env_pair_rev(a: &SidecarEnv, b: &mut SidecarEnv) -> i32 {
    b.count += a.count;
    b.count
}

/// The sum of two objects' `count`: shared arguments may be one object.
/// @param a,b Two `SidecarEnv`s.
#[miniextendr(noexport)]
pub fn sidecar_env_sum(a: &SidecarEnv, b: &SidecarEnv) -> i32 {
    a.count + b.count
}

/// [`sidecar_env_bump_arg`] for an optional object: `NULL` holds nothing and
/// returns `NA`.
/// @param obj A `SidecarEnv` or `NULL`.
/// @param f An R function of no arguments.
#[miniextendr(noexport)]
pub fn sidecar_env_bump_opt(obj: Option<&mut SidecarEnv>, f: SEXP) -> Option<i32> {
    call_back(f);
    let obj = obj?;
    obj.count += 1;
    Some(obj.count)
}

/// [`sidecar_env_bump_arg`] through the R object: also keeps `f` in
/// `raw_slot` (a sidecar field the struct doesn't hold) and returns the
/// object itself.
/// @param obj A `SidecarEnv`.
/// @param f An R function of no arguments.
#[miniextendr(noexport)]
pub fn sidecar_env_bump_view(mut obj: ExternalPtrMut<'_, SidecarEnv>, f: SEXP) -> SEXP {
    call_back(f);
    obj.count += 1;
    SidecarEnv::set_raw_slot(&mut obj, f);
    ExternalPtrMut::as_sexp(&obj)
}

/// Moves the value out of `obj` and returns its `count`. An `ExternalPtr<T>`
/// argument takes no borrow, so this fails only while a running call holds
/// the object.
/// @param obj A `SidecarEnv`.
#[miniextendr(noexport)]
pub fn sidecar_env_take(obj: ExternalPtr<SidecarEnv>) -> i32 {
    ExternalPtr::into_inner(obj).count
}

/// Borrows the two objects of `objs` with `borrow()` / `borrow_mut()`. With
/// `exclusive_first`, adds the second's `count` to the first's and returns
/// it; otherwise returns their sum.
/// @param objs A list of two `SidecarEnv`s.
/// @param exclusive_first Whether to borrow the first object mutably.
#[miniextendr(noexport)]
pub fn sidecar_env_borrow_handles(
    objs: Vec<ExternalPtr<SidecarEnv>>,
    exclusive_first: bool,
) -> i32 {
    let [first, second] =
        <[_; 2]>::try_from(objs).unwrap_or_else(|_| panic!("expected two objects"));
    if exclusive_first {
        let mut first = first.borrow_mut();
        first.count += second.borrow().count;
        first.count
    } else {
        first.borrow().count + second.borrow().count
    }
}
// endregion

// region: R6 - active bindings: obj$field, obj$field <- value

/// Demonstrates R6 class system.
/// Generates active bindings that integrate with R6Class.
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(r6)]
pub struct SidecarR6 {
    #[r_data]
    _r: RSidecar,

    #[r_data]
    pub value: i32,

    #[r_data(setter = "visible")]
    pub label: String,
}

/// R6 class registration for SidecarR6 with active binding sidecar accessors.
/// @field value Integer sidecar field (active binding).
/// @field label Character sidecar field (active binding); direct setter calls return visibly.
#[miniextendr(r6(r_data_accessors))]
impl SidecarR6 {
    /// Create a new SidecarR6 with initial values.
    /// @param value Integer sidecar field.
    /// @param label Character sidecar field.
    pub fn new(value: i32, label: String) -> Self {
        SidecarR6 {
            _r: RSidecar,
            value,
            label,
        }
    }
}

/// Test creating a SidecarR6 with R6 active binding accessors.
/// @param value Integer sidecar field.
/// @param label Character sidecar field.
/// @examples
/// obj <- SidecarR6$new(1L, "before")
/// set_label <- activeBindingFunction("label", obj)
/// result <- withVisible(set_label("after"))
/// stopifnot(result$visible, identical(result$value, obj), obj$label == "after")
/// stopifnot(!withVisible(obj$label <- "assigned")$visible)
#[miniextendr]
pub fn rdata_sidecar_r6_new(value: i32, label: String) -> ExternalPtr<SidecarR6> {
    ExternalPtr::new(SidecarR6 {
        _r: RSidecar,
        value,
        label,
    })
}
// endregion

// region: S3 bulk reads of direct slots (#2807)

/// A hidden slot separates public slots. The R name of the first differs
/// from its Rust name, and the second can be NULL.
#[derive(miniextendr_api::ExternalPtr)]
#[externalptr(s3, restored(class = "batch_saved", refuse = "every_read"))]
pub struct SidecarBatch {
    #[r_data]
    _r: RSidecar,
    #[r_data(name = "items")]
    pub r_items: Sidecar<SEXP>,
    #[r_data]
    hidden: Sidecar<i32>,
    #[r_data]
    pub extra: Sidecar<SEXP>,
    #[r_data(read_only)]
    pub version: Sidecar<i32>,
}

/// @noRd
#[miniextendr(s3(r_data_accessors = "get"), internal)]
impl SidecarBatch {
    pub fn new(items: SEXP) -> Self {
        Self {
            _r: RSidecar,
            r_items: Sidecar::new(items),
            hidden: Sidecar::new(-1),
            extra: Sidecar::new(SEXP::nil()),
            version: Sidecar::new(1),
        }
    }
}

/// Leave pending replacements in two slots for the next field read.
#[miniextendr(noexport)]
pub fn sidecar_batch_replace(x: &mut SidecarBatch, items: SEXP) {
    x.r_items = Sidecar::new(items);
    x.version = Sidecar::new(2);
}

// endregion

// region: S3 - standalone accessors: SidecarS3_get_data(x), SidecarS3_set_data(x, value)

/// Demonstrates S3 class system.
/// Generates the standalone `SidecarS3_get_data()` / `SidecarS3_set_data()`,
/// and S3 methods that take the handle to reach the `tags` sidecar value.
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(s3)]
pub struct SidecarS3 {
    #[r_data]
    _r: RSidecar,

    #[r_data]
    pub data: f64,

    /// Tags kept in the pointer's protection list.
    #[r_data]
    pub tags: Sidecar<Vec<String>>,
}

/// S3 class registration for SidecarS3: the methods take the handle, which
/// is how a method reads a `Sidecar` value. With `s3(r_data_accessors)`,
/// `x$tags` / `x[["tags"]]` read a field and `x$tags <- value` writes it.
#[miniextendr(s3(r_data_accessors))]
impl SidecarS3 {
    /// Create a SidecarS3 with no tags.
    /// @param data Numeric sidecar field.
    pub fn new(data: f64) -> Self {
        SidecarS3 {
            _r: RSidecar,
            data,
            tags: Sidecar::new(vec![]),
        }
    }

    /// Number of `tags`, read through the handle.
    pub fn tag_count(self: ExternalPtrRef<'_, Self>) -> i32 {
        i32::try_from(Self::tags(&self).len()).expect("tag count exceeds i32")
    }

    /// Appends `tag` to `tags` through the handle.
    /// @param tag The tag to append.
    pub fn add_tag(mut self: ExternalPtrMut<'_, Self>, tag: String) {
        let mut tags = Self::tags(&self);
        tags.push(tag);
        Self::set_tags(&mut self, tags);
    }
}

/// Test creating a SidecarS3 with a sidecar field.
/// @param data Numeric sidecar field.
#[miniextendr]
pub fn rdata_sidecar_s3_new(data: f64) -> ExternalPtr<SidecarS3> {
    ExternalPtr::new(SidecarS3::new(data))
}
// endregion

// region: S3, getters only and a list's lookup: the class writes its fields with its own `$<-`

/// An S3 class whose fields `$` / `[[` read (`s3(r_data_accessors = "get")`)
/// with a list's lenience (`lookup = "list"`): an unknown name or `NA` reads
/// `NULL` and `[[` takes a logical or a fractional position, but a prefix of
/// a name is no name (#1922). Its own `$<-` is copy-on-modify: it returns a
/// new object, so a copy made before the assignment keeps its value.
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(s3)]
pub struct SidecarS3Get {
    #[r_data]
    _r: RSidecar,

    #[r_data]
    pub level: i32,

    /// Notes kept in the pointer's protection list.
    #[r_data]
    pub notes: Sidecar<Vec<String>>,
}

/// S3 class registration for SidecarS3Get: generated getters with a list's
/// lookup, and a hand-written copy-on-modify `$<-`.
#[miniextendr(s3(r_data_accessors = "get", lookup = "list"))]
impl SidecarS3Get {
    /// Create a SidecarS3Get with no notes.
    /// @param level Integer sidecar field.
    pub fn new(level: i32) -> Self {
        SidecarS3Get {
            _r: RSidecar,
            level,
            notes: Sidecar::new(vec![]),
        }
    }

    /// Copy-on-modify `$<-`: a new object with `level` set to `value`, the
    /// notes copied; the receiver keeps its value.
    /// @param name A field name; `$<-` sets only `level`.
    /// @param value The new value of the field.
    #[miniextendr(s3(generic = "$<-"))]
    pub fn with_level(self: ExternalPtrRef<'_, Self>, name: &str, value: i32) -> Self {
        assert!(name == "level", "only `level` can be set, not `{name}`");
        SidecarS3Get {
            _r: RSidecar,
            level: value,
            notes: Sidecar::new(Self::notes(&self)),
        }
    }
}
// endregion

// region: S3 with computed fields, R names and the package's restored classes (#1883, #1891)

/// An S3 class with `Computed` fields interleaved with `Sidecar` and struct
/// fields, R field names that differ from the Rust identifiers, and its own
/// condition classes and message for a pointer restored from a saved
/// session (`#[externalptr(restored(...))]`).
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(
    s3,
    restored(
        class = ["sidecar_computed_saved", "sidecar_computed_error"],
        message = "this SidecarComputed was saved; build a new one with new_sidecarcomputed()"
    )
)]
pub struct SidecarComputed {
    #[r_data]
    _r: RSidecar,

    /// `base * 2`, computed from the Rust value.
    #[r_data(get = "Self::doubled")]
    pub doubled: Computed,

    /// Keys kept in the pointer's protection list; `keys` in R.
    #[r_data(name = "keys")]
    pub r_keys: Sidecar<Vec<i32>>,

    /// A computed field whose value is `NULL`.
    #[r_data(get = "Self::nothing")]
    pub nothing: Computed,

    /// The base value, a struct field.
    #[r_data]
    pub base: i32,

    /// A computed field whose getter raises its own classed error.
    #[r_data(get = "Self::boom")]
    pub boom: Computed,

    /// Any R value, kept in the pointer's protection list; `table` in R.
    #[r_data(name = "table")]
    pub r_table: Sidecar<SEXP>,
}

/// The getters of the computed fields: plain Rust functions of `&Self`.
impl SidecarComputed {
    fn doubled(&self) -> i32 {
        self.base * 2
    }

    fn nothing(&self) {}

    fn boom(&self) -> i32 {
        miniextendr_api::rust_error!(
            class = "sidecar_computed_boom",
            "boom: base is {}",
            self.base
        )
    }
}

/// S3 class registration for SidecarComputed: the generated `$` / `[[` /
/// `$<-` / `[[<-` read and write the fields, and `key_count()` takes the
/// handle (the path a restored pointer refuses with the package's classes).
#[miniextendr(s3(r_data_accessors))]
impl SidecarComputed {
    /// Create a SidecarComputed whose `keys` are `1:base` and whose `table` is `NULL`.
    /// @param base The base value.
    pub fn new(base: i32) -> Self {
        SidecarComputed {
            _r: RSidecar,
            doubled: Computed,
            r_keys: Sidecar::new((1..=base).collect()),
            nothing: Computed,
            base,
            boom: Computed,
            r_table: Sidecar::new(SEXP::nil()),
        }
    }

    /// Number of `keys`, read through the handle.
    pub fn key_count(self: ExternalPtrRef<'_, Self>) -> i32 {
        i32::try_from(Self::r_keys(&self).len()).expect("key count exceeds i32")
    }
}

/// The `keys` of a `SidecarComputed`, through an `ExternalPtr<T>` argument.
/// @param ptr A `SidecarComputed` pointer.
#[miniextendr]
pub fn sidecar_computed_keys(ptr: ExternalPtr<SidecarComputed>) -> Vec<i32> {
    SidecarComputed::r_keys(&ptr)
}
// endregion

// region: S3, a class the package builds itself (#1891)

/// A list-like S3 class whose objects the package builds in R: the impl
/// block below has no constructor and no methods, `class = "handmade_rec"`
/// names the R class, and `new_handmade_rec()` (`R/sidecar_handmade.R`)
/// classes the pointer `rdata_sidecar_handmade_new()` returns by hand. `id`
/// is a prefix of `ids`, so `x$id` tests that an exact name beats a prefix.
///
/// The package raises every error under its own classes: the readers' own
/// errors get `field_error(class)` in front (#1899), and a restored pointer
/// is refused on every read, `names()` and an unknown name included, with
/// the package's classes and message (`refuse = "every_read"`, #1901).
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(
    s3,
    field_error(class = ["handmade_error_field", "handmade_error"]),
    restored(
        class = ["handmade_error_saved", "handmade_error"],
        message = "this handmade_rec was saved; build a new one with new_handmade_rec()",
        refuse = "every_read"
    )
)]
pub struct SidecarHandmade {
    #[r_data]
    _r: RSidecar,

    /// The id, a struct field.
    #[r_data]
    pub id: i32,

    /// `1:id`, kept in the pointer's protection list; `ids` in R.
    #[r_data(name = "ids")]
    pub r_ids: Sidecar<Vec<i32>>,

    /// `"rec-<id>"`, computed from the Rust value.
    #[r_data(get = "Self::label")]
    pub label: Computed,

    /// Any R value, `NULL` until set; `extra` in R.
    #[r_data(name = "extra")]
    pub r_extra: Sidecar<SEXP>,
}

impl SidecarHandmade {
    fn label(&self) -> String {
        format!("rec-{}", self.id)
    }
}

// The package documents the class on its own page (R/sidecar_handmade.R), so
// the impl docs join it with `@rdname`, adding no alias or title.
/// The readers of `handmade_rec` (`$`, `[[`, `names()`, `as.list()` and
/// `.DollarNames()`), for a pointer the package classes by hand.
/// @rdname handmade_rec
#[miniextendr(s3(r_data_accessors = "get"), class = "handmade_rec")]
impl SidecarHandmade {}

/// A `SidecarHandmade` pointer with no class attribute, which
/// `new_handmade_rec()` classes.
/// @param id The id; the `ids` are `1:id`.
#[miniextendr]
pub fn rdata_sidecar_handmade_new(id: i32) -> ExternalPtr<SidecarHandmade> {
    ExternalPtr::new(SidecarHandmade {
        _r: RSidecar,
        id,
        r_ids: Sidecar::new((1..=id).collect()),
        label: Computed,
        r_extra: Sidecar::new(SEXP::nil()),
    })
}
// endregion

// region: S3, the type's own refusal message (#1920, #1921)

/// A record read with the default lookup (#1921): exact names and
/// whole-number positions only, so `x$st` is an error rather than
/// `x$steps`, and an unknown name raises `miniextendr_no_field` as it does
/// on assignment. Its receiver refusals carry the package's own message
/// (`field_error(message)`, #1920), its unknown-name error adds the
/// package's hint after the field list (`field_error(no_field_hint)`,
/// #2112), a list of the class without a pointer is refused with the
/// package's reason (`restored(no_handle)`, #2218), and a saved copy is
/// refused on every read.
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(
    s3,
    field_error(
        class = ["strict_error_field", "strict_error"],
        message = "not a strict_rec; build one with new_strict_rec()",
        no_field_hint = "`x$%s` and `x[[\"%s\"]]` read fields only; the steps are `x$steps`."
    ),
    restored(
        class = ["strict_error_saved", "strict_error"],
        no_handle = "this strict_rec holds no record: it was saved before a strict_rec kept one; build one with new_strict_rec()",
        refuse = "every_read"
    )
)]
pub struct SidecarStrict {
    #[r_data]
    _r: RSidecar,

    /// The id, a struct field.
    #[r_data]
    pub id: i32,

    /// `1:id`, kept in the pointer's protection list; `steps` in R, which
    /// `st` is a prefix of.
    #[r_data(name = "steps")]
    pub r_steps: Sidecar<Vec<i32>>,
}

/// The readers of `strict_rec`.
#[miniextendr(s3(r_data_accessors = "get"), class = "strict_rec")]
impl SidecarStrict {
    /// Return the stored id as an integer.
    #[miniextendr(s3(generic = "as.integer"))]
    pub fn record_id(&self) -> i32 {
        self.id
    }

    /// Create a `strict_rec` whose `steps` are `1:id`.
    /// @param id The id.
    pub fn new(id: i32) -> Self {
        SidecarStrict {
            _r: RSidecar,
            id,
            r_steps: Sidecar::new((1..=id).collect()),
        }
    }
}
// endregion

// region: S4 - standalone accessors: SidecarS4_get_slot_int(x), ...

/// Demonstrates S4 class system.
/// Generates the standalone `SidecarS4_get_*()` / `SidecarS4_set_*()`, and
/// S4 methods that take the handle to reach the `history` sidecar value.
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(s4)]
pub struct SidecarS4 {
    #[r_data]
    _r: RSidecar,

    #[r_data]
    pub slot_int: i32,

    #[r_data(setter = "visible")]
    pub slot_real: f64,

    #[r_data]
    pub slot_str: String,

    /// Values `record()` kept, in the pointer's protection list.
    #[r_data]
    pub history: Sidecar<Vec<f64>>,
}

/// S4 class registration for SidecarS4: the methods take the handle, which
/// is how a method reads a `Sidecar` value. With `s4(r_data_accessors)`,
/// `o$history` and `o[["history"]]` both read and write the same field.
#[miniextendr(s4(r_data_accessors))]
impl SidecarS4 {
    /// Create a SidecarS4 with an empty history.
    /// @param slot_int Integer sidecar field.
    /// @param slot_real Numeric sidecar field.
    /// @param slot_str Character sidecar field.
    pub fn new(slot_int: i32, slot_real: f64, slot_str: String) -> Self {
        SidecarS4 {
            _r: RSidecar,
            slot_int,
            slot_real,
            slot_str,
            history: Sidecar::new(vec![]),
        }
    }

    /// Number of values `record()` kept, read through the handle.
    pub fn history_len(self: ExternalPtrRef<'_, Self>) -> i32 {
        i32::try_from(Self::history(&self).len()).expect("history length exceeds i32")
    }

    /// Appends `value` to `history` through the handle.
    /// @param value The value to keep.
    pub fn record(mut self: ExternalPtrMut<'_, Self>, value: f64) {
        let mut history = Self::history(&self);
        history.push(value);
        Self::set_history(&mut self, history);
    }
}

/// Test creating a SidecarS4 with sidecar fields.
/// @param slot_int Integer sidecar field.
/// @param slot_real Numeric sidecar field.
/// @param slot_str Character sidecar field.
#[miniextendr]
pub fn rdata_sidecar_s4_new(
    slot_int: i32,
    slot_real: f64,
    slot_str: String,
) -> ExternalPtr<SidecarS4> {
    ExternalPtr::new(SidecarS4::new(slot_int, slot_real, slot_str))
}
// endregion

// region: S7 - properties via new_property()

/// Demonstrates S7 class system.
/// With `s7(r_data_accessors)`, the fields are S7 properties (`obj@prop_int`),
/// and the methods take the handle to reach the `scores` sidecar value.
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(s7)]
pub struct SidecarS7 {
    #[r_data]
    _r: RSidecar,

    #[r_data(prop_doc = "An integer sidecar property.", setter = "visible")]
    pub prop_int: i32,

    #[r_data(prop_doc = "A logical sidecar property.")]
    pub prop_flag: bool,

    #[r_data(prop_doc = "A character sidecar property.", setter = "invisible")]
    pub prop_name: String,

    #[r_data(prop_doc = "A narrow integer with a reserved R name.")]
    pub r#for: i16,

    #[r_data(prop_doc = "A signed byte sidecar property.")]
    pub tiny: i8,

    #[r_data(prop_doc = "A single-precision sidecar property.")]
    pub fraction: f32,

    /// Scores kept in the pointer's protection list. The S7 property is
    /// `scores` (`name = "scores"`); Rust reads `Self::r_scores(&ptr)`.
    #[r_data(
        prop_doc = "Scores kept in the pointer's protection list.",
        name = "scores"
    )]
    pub r_scores: Sidecar<Vec<f64>>,
}

/// S7 class registration for SidecarS7 with property-based sidecar accessors.
#[miniextendr(s7(r_data_accessors))]
impl SidecarS7 {
    /// Create a new SidecarS7 with initial values and no scores.
    /// @param prop_int Integer sidecar field.
    /// @param prop_flag Logical sidecar field.
    /// @param prop_name Character sidecar field.
    pub fn new(prop_int: i32, prop_flag: bool, prop_name: String) -> Self {
        SidecarS7 {
            _r: RSidecar,
            prop_int,
            prop_flag,
            prop_name,
            r#for: -2,
            tiny: -1,
            fraction: 1.5,
            r_scores: Sidecar::new(vec![]),
        }
    }

    /// Sum of `scores`, read through the handle.
    pub fn score_total(self: ExternalPtrRef<'_, Self>) -> f64 {
        Self::r_scores(&self).iter().sum()
    }

    /// Appends `score` to `scores` through the handle.
    /// @param score The score to append.
    pub fn add_score(mut self: ExternalPtrMut<'_, Self>, score: f64) {
        let mut scores = Self::r_scores(&self);
        scores.push(score);
        Self::set_r_scores(&mut self, scores);
    }
}

/// Test creating a SidecarS7 with S7 property-based sidecar accessors.
/// @param prop_int Integer sidecar field.
/// @param prop_flag Logical sidecar field.
/// @param prop_name Character sidecar field.
#[miniextendr]
pub fn rdata_sidecar_s7_new(
    prop_int: i32,
    prop_flag: bool,
    prop_name: String,
) -> ExternalPtr<SidecarS7> {
    ExternalPtr::new(SidecarS7::new(prop_int, prop_flag, prop_name))
}
// endregion

// region: Vctrs - standalone accessors

/// Demonstrates vctrs class system.
/// Generates the standalone `SidecarVctrs_get_*()` / `SidecarVctrs_set_*()`.
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(vctrs)]
pub struct SidecarVctrs {
    #[r_data]
    _r: RSidecar,

    #[r_data]
    pub vec_data: Vec<f64>,

    #[r_data]
    pub vec_label: String,
}

/// Vctrs class registration for SidecarVctrs.
// Without a constructor, no Rust type says what the class holds.
#[miniextendr(vctrs(kind = "vctr", base = "double"))]
impl SidecarVctrs {}

/// Test creating a SidecarVctrs with vctrs-compatible sidecar fields.
/// @param vec_data Numeric vector sidecar field.
/// @param vec_label Character sidecar field.
#[miniextendr]
pub fn rdata_sidecar_vctrs_new(vec_data: Vec<f64>, vec_label: String) -> ExternalPtr<SidecarVctrs> {
    ExternalPtr::new(SidecarVctrs {
        _r: RSidecar,
        vec_data,
        vec_label,
    })
}
// endregion

// region: Sidecar<SEXP> fields holding various R types

/// Tests `Sidecar<SEXP>` fields with various R types.
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(env)]
pub struct SidecarRawSexp {
    #[r_data]
    _r: RSidecar,

    /// Any R value - integer vector
    #[r_data]
    pub int_vec: Sidecar<SEXP>,

    /// Any R value - real vector
    #[r_data]
    pub real_vec: Sidecar<SEXP>,

    /// Any R value - character vector
    #[r_data]
    pub char_vec: Sidecar<SEXP>,

    /// Any R value - list
    #[r_data]
    pub list_val: Sidecar<SEXP>,

    /// Any R value - function/closure
    #[r_data]
    pub func_val: Sidecar<SEXP>,

    /// Any R value - environment
    #[r_data]
    pub env_val: Sidecar<SEXP>,
}

/// Env class registration for SidecarRawSexp (raw SEXP slot testing).
#[miniextendr(env)]
impl SidecarRawSexp {}

/// Test creating a SidecarRawSexp with every `Sidecar<SEXP>` field `NULL`.
#[miniextendr]
pub fn rdata_sidecar_rawsexp_new() -> ExternalPtr<SidecarRawSexp> {
    ExternalPtr::new(SidecarRawSexp {
        _r: RSidecar,
        int_vec: Sidecar::new(SEXP::nil()),
        real_vec: Sidecar::new(SEXP::nil()),
        char_vec: Sidecar::new(SEXP::nil()),
        list_val: Sidecar::new(SEXP::nil()),
        func_val: Sidecar::new(SEXP::nil()),
        env_val: Sidecar::new(SEXP::nil()),
    })
}
// endregion

// region: u8 (raw) scalar test

/// Tests u8 scalar field (maps to R raw).
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(env)]
pub struct SidecarRaw {
    #[r_data]
    _r: RSidecar,

    #[r_data]
    pub byte_val: u8,
}

/// Env class registration for SidecarRaw (u8 scalar sidecar testing).
#[miniextendr(env)]
impl SidecarRaw {}

/// Test creating a SidecarRaw with a u8 scalar sidecar field.
/// @param byte_val Raw byte value for the sidecar field.
#[miniextendr]
pub fn rdata_sidecar_raw_new(byte_val: u8) -> ExternalPtr<SidecarRaw> {
    ExternalPtr::new(SidecarRaw {
        _r: RSidecar,
        byte_val,
    })
}
// endregion

// region: Panic / error-transport fixtures

/// Field type whose `IntoR` conversion always panics.
///
/// Used to prove that a panic inside a sidecar getter body is caught by the
/// accessor's `with_r_unwind_protect` guard and re-raised as a structured R
/// condition instead of unwinding across the `extern "C-unwind"` FFI frame.
#[derive(Debug, Clone, Default)]
pub struct PanicOnGet;

impl miniextendr_api::into_r::IntoR for PanicOnGet {
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        panic!("intentional panic in sidecar getter (PanicOnGet)")
    }
}

impl miniextendr_api::TryFromSexp for PanicOnGet {
    type Error = &'static str;

    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(_sexp: SEXP) -> Result<Self, Self::Error> {
        Err("PanicOnGet cannot be constructed from an R value")
    }
}

/// Sidecar struct whose only slot panics on read (and fails conversion on
/// write) — exercises the accessor guard + condition transport end to end.
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(env)]
pub struct SidecarPanicky {
    #[r_data]
    _r: RSidecar,

    /// Getter panics; setter always fails conversion.
    #[r_data]
    pub boom: PanicOnGet,
}

/// Env class registration for SidecarPanicky (panic-transport testing).
#[miniextendr(env)]
impl SidecarPanicky {}

/// Test creating a SidecarPanicky whose `boom` getter panics on access.
#[miniextendr]
pub fn rdata_sidecar_panicky_new() -> ExternalPtr<SidecarPanicky> {
    ExternalPtr::new(SidecarPanicky {
        _r: RSidecar,
        boom: PanicOnGet,
    })
}
// endregion

// region: Typed Sidecar<T> fields on an R6 class, filled and read from Rust

/// R6 class whose `keys` live in the external pointer's protection list,
/// filled by a plain constructor and read back from Rust through the handle.
///
/// `keys` gets both Rust accessors, `label` only the getter, `note` only
/// the setter; `cache` is private, so only Rust reaches it. R gets its
/// accessors for every `pub` field whatever the Rust option. A method that
/// needs a sidecar value takes the object (`self: ExternalPtrRef<'_, Self>` /
/// `self: ExternalPtrMut<'_, Self>`), since the struct holds nothing that
/// points back at its pointer (#1856).
#[derive(miniextendr_api::ExternalPtr, Debug, Clone)]
#[externalptr(r6)]
pub struct SidecarSlotR6 {
    #[r_data]
    _r: RSidecar,

    /// Integer keys, `1:n` from the constructor.
    #[r_data(ref, mut)]
    pub keys: Sidecar<Vec<i32>>,

    /// Number of keys the constructor built (a struct field).
    #[r_data]
    pub n: i32,

    /// A label Rust only reads; R reads and writes it. Its Rust name differs
    /// from its R name (`name = "label"`): the active binding, the
    /// standalone accessors and the field list use `label` (#1891).
    #[r_data(ref, name = "label")]
    pub r_label: Sidecar<String>,

    /// A note Rust only writes; R reads and writes it.
    #[r_data(mut)]
    pub note: Sidecar<String>,

    /// A private cache: no R accessor.
    #[r_data]
    cache: Sidecar<Option<List>>,
}

/// A trait impl receives the struct, not the handle, so it can show only the
/// struct fields; the sidecar values are out of its reach.
impl std::fmt::Display for SidecarSlotR6 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "n={}", self.n)
    }
}

/// R6 class with typed `Sidecar<T>` fields.
/// @field keys Integer keys `1:n`, built by the constructor (active binding).
/// @field n Number of keys the constructor built (active binding).
/// @field label A label the constructor sets to `"fresh"` (active binding).
/// @field note A note Rust writes with `write_note()` (active binding).
#[miniextendr(r6(r_data_accessors))]
impl SidecarSlotR6 {
    /// Create a SidecarSlotR6 whose `keys` are `1:n`, set from Rust.
    /// @param n Number of keys.
    pub fn new(n: i32) -> Self {
        SidecarSlotR6 {
            _r: RSidecar,
            keys: Sidecar::new((1..=n).collect()),
            n,
            r_label: Sidecar::new(String::from("fresh")),
            note: Sidecar::new(String::new()),
            cache: Sidecar::default(),
        }
    }

    /// Length of `keys`, read from Rust through the handle.
    pub fn key_count(self: ExternalPtrRef<'_, Self>) -> i32 {
        i32::try_from(Self::keys(&self).len()).expect("keys length exceeds i32")
    }

    /// Length of `label`, read from Rust (a `ref`-only field, named
    /// `r_label` in Rust).
    pub fn label_len(self: ExternalPtrRef<'_, Self>) -> i32 {
        i32::try_from(Self::r_label(&self).len()).expect("label length exceeds i32")
    }

    /// Writes `note` from Rust (a `mut`-only field).
    /// @param note The new note.
    pub fn write_note(mut self: ExternalPtrMut<'_, Self>, note: String) {
        Self::set_note(&mut self, note);
    }

    /// Appends `key` to `keys` from Rust, through the mutable handle.
    /// @param key The key to append.
    pub fn push_key(mut self: ExternalPtrMut<'_, Self>, key: i32) {
        let mut keys = Self::keys(&self);
        keys.push(key);
        Self::set_keys(&mut self, keys);
    }

    /// Keep `value` in the private `cache`.
    /// @param value Any R list.
    pub fn remember(mut self: ExternalPtrMut<'_, Self>, value: List) {
        Self::set_cache(&mut self, Some(value));
    }

    /// The list `remember()` kept; `NULL` before.
    pub fn recall(self: ExternalPtrRef<'_, Self>) -> SEXP {
        Self::cache(&self).into_sexp()
    }

    /// Reads `keys` from another thread: an error, since sidecar accessors
    /// run on R's main thread only. Returns the panic message.
    pub fn keys_off_thread(self: ExternalPtrRef<'_, Self>) -> String {
        struct SendRef<'a>(&'a ExternalPtrRef<'a, SidecarSlotR6>);
        // SAFETY: the referent outlives the scoped thread, and the accessor
        // panics on the thread check before it touches R.
        unsafe impl Send for SendRef<'_> {}
        let this = SendRef(&self);
        let outcome = std::thread::scope(|scope| {
            scope
                .spawn(move || {
                    let this = this;
                    let _ = SidecarSlotR6::keys(this.0);
                })
                .join()
        });
        match outcome {
            Ok(()) => String::from("no error"),
            Err(payload) => {
                miniextendr_api::unwind_protect::panic_payload_to_string(&*payload).into_owned()
            }
        }
    }

    /// A copy of this object in a new external pointer: `ExternalPtr::clone`
    /// copies the struct and shares the sidecar values as R objects, so a
    /// write to a field on either side replaces that side's slot only. The
    /// handle receiver takes no borrow; `clone` takes a shared one.
    pub fn duplicate(self: ExternalPtr<Self>) -> ExternalPtr<Self> {
        self.clone()
    }

    /// Replaces the whole value through `DerefMut`: `n` keys again, no cache.
    /// Both sides see the new values at their next access.
    /// @param n Number of keys.
    pub fn reset(mut self: ExternalPtrMut<'_, Self>, n: i32) {
        *self = Self::new(n);
    }

    /// Rebuilds the value by value (`self -> Self`): `n` grows by `extra` and
    /// the private `cache` is set to `list(extra)`; `keys`, `label` and
    /// `note` stay in the pointer across the call.
    /// @param extra Added to `n` and kept in the cache.
    pub fn rebuilt(self, extra: i32) -> Self {
        Self {
            n: self.n + extra,
            cache: Sidecar::new(Some(vec![extra].into_list())),
            ..self
        }
    }
}

/// RDisplay trait ABI registration for SidecarSlotR6: `as_r_string()` goes
/// through the trait-impl receiver path, which sees the struct only.
#[miniextendr(r6)]
impl miniextendr_api::adapter_traits::RDisplay for SidecarSlotR6 {}

/// A trait whose methods take the owner (`ExternalPtrRef` /
/// `ExternalPtrMut`), so they reach the `Sidecar` values that a `&self`
/// trait method such as `RDisplay` above cannot (#1880).
#[miniextendr]
pub trait SidecarKeys: miniextendr_api::TypedExternal {
    fn owner_keys(self: ExternalPtrRef<'_, Self>) -> Vec<i32>;
    fn set_owner_keys(self: ExternalPtrMut<'_, Self>, x: Vec<i32>);
}

/// SidecarKeys for SidecarSlotR6: both methods use `keys` through the owner.
/// The argument is named `x`, a name the generated wrappers must leave to the
/// user rather than bind to the receiver.
#[miniextendr(r6)]
impl SidecarKeys for SidecarSlotR6 {
    fn owner_keys(self: ExternalPtrRef<'_, Self>) -> Vec<i32> {
        Self::keys(&self)
    }
    /// @param x The new keys.
    fn set_owner_keys(mut self: ExternalPtrMut<'_, Self>, x: Vec<i32>) {
        Self::set_keys(&mut self, x);
    }
}

/// Swaps the Rust values of two pointers. The sidecar values stay with each
/// pointer: they live in its protection list.
/// @param a,b Two `SidecarSlotR6` pointers.
#[miniextendr]
pub fn sidecar_swap(a: &mut SidecarSlotR6, b: &mut SidecarSlotR6) {
    std::mem::swap(a, b);
}

/// Moves the value out of `ptr` (whose R object is cleared) and wraps it
/// again: the sidecar values of `ptr` travel with it.
/// @param ptr A `SidecarSlotR6` pointer.
#[miniextendr]
pub fn sidecar_rewrap(ptr: ExternalPtr<SidecarSlotR6>) -> ExternalPtr<SidecarSlotR6> {
    ExternalPtr::new(ExternalPtr::into_inner(ptr))
}

/// Clones the handle: a new pointer sharing the sidecar values as R objects.
/// @param ptr A `SidecarSlotR6` pointer.
#[miniextendr]
pub fn sidecar_clone_handle(ptr: ExternalPtr<SidecarSlotR6>) -> ExternalPtr<SidecarSlotR6> {
    ptr.clone()
}

/// Clones `source`'s value into `target` in place (`ExternalPtr::clone_from`):
/// `target` reads `source`'s struct fields and sidecar values afterwards.
/// @param target,source Two `SidecarSlotR6` pointers.
#[miniextendr]
pub fn sidecar_clone_from(
    mut target: ExternalPtr<SidecarSlotR6>,
    source: ExternalPtr<SidecarSlotR6>,
) {
    target.clone_from(&source);
}

/// The `keys` of a pointer, read through the handle accessor
/// `SidecarSlotR6::keys(&ptr)`.
/// @param ptr A `SidecarSlotR6` pointer.
#[miniextendr]
pub fn sidecar_keys_via_handle(ptr: ExternalPtr<SidecarSlotR6>) -> Vec<i32> {
    SidecarSlotR6::keys(&ptr)
}

/// A wrapped struct holding another sidecar object by its handle: the inner
/// handle keeps the inner pointer alive, and reads its own pointer's values.
/// That is the pattern for nesting a struct with `Sidecar` fields.
#[derive(miniextendr_api::ExternalPtr, Debug)]
#[externalptr(r6)]
pub struct SidecarNest {
    #[r_data]
    _r: RSidecar,

    /// The inner object's handle, a plain Rust field.
    inner: ExternalPtr<SidecarSlotR6>,

    /// The outer struct's own sidecar field.
    #[r_data]
    pub tag: Sidecar<String>,
}

/// R6 class nesting a `SidecarSlotR6` handle as a plain field.
/// @field tag The outer struct's own sidecar value (active binding).
#[miniextendr(r6(r_data_accessors))]
impl SidecarNest {
    /// Create a SidecarNest whose inner object has `n` keys.
    /// @param n Number of inner keys.
    pub fn new(n: i32) -> Self {
        SidecarNest {
            _r: RSidecar,
            inner: ExternalPtr::new(SidecarSlotR6::new(n)),
            tag: Sidecar::new(String::from("outer")),
        }
    }

    /// The inner object's `keys`, through its handle.
    pub fn inner_keys(&self) -> Vec<i32> {
        SidecarSlotR6::keys(&self.inner)
    }

    /// Writes the inner object's `keys` through its handle.
    /// @param keys The new inner keys.
    pub fn set_inner_keys(&mut self, keys: Vec<i32>) {
        SidecarSlotR6::set_keys(&mut self.inner, keys);
    }
}

/// Rewrites the version in the type ID a restored pointer keeps in
/// `prot[0]` (`crate@version::module::Type`), so the pointer reads as a
/// save by `version` of this package. `x` must be an external pointer
/// without an address (after `readRDS()` / `unserialize()`), as a saved
/// pointer comes back; the type ID is left as it is for a live one.
/// @param x A restored external pointer.
/// @param version The version to write, e.g. `"0.0.1"`.
#[miniextendr(noexport)]
pub fn sidecar_rewrite_saved_version(x: SEXP, version: String) {
    assert_eq!(
        x.type_of(),
        SEXPTYPE::EXTPTRSXP,
        "`x` is an external pointer"
    );
    // SAFETY: on R's main thread (a `#[miniextendr]` fn); `x` is an EXTPTRSXP.
    unsafe { miniextendr_api::externalptr::rewrite_stored_version_for_tests(x, &version) };
}

/// Allocate garbage so a GC runs between the writes and the reads.
fn churn() {
    for i in 0..64 {
        let _garbage = vec![f64::from(i); 64].into_sexp();
    }
}

/// Flush, read, write, clone, swap and load `Sidecar<T>` fields through the
/// handle, churn the GC between the steps, and read every value back.
///
/// Regression fixture for #1846: a sidecar field used to hold a bare `SEXP`
/// that nothing rooted. Here every value is referenced only by its slot. No
/// arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_sidecar_fields() {
    // Flush at creation; writes through the handle.
    let mut handles: Vec<ExternalPtr<SidecarSlotR6>> = (1..=8)
        .map(|n| ExternalPtr::new(SidecarSlotR6::new(n)))
        .collect();
    for (i, handle) in (0i32..).zip(handles.iter_mut()) {
        SidecarSlotR6::set_cache(handle, Some(vec![i; 16].into_list()));
        SidecarSlotR6::push_key(handle.borrow_mut(), 100 + i);
    }
    churn();
    for (i, handle) in (0i32..).zip(&handles) {
        let mut expected: Vec<i32> = (1..=i + 1).collect();
        expected.push(100 + i);
        assert_eq!(SidecarSlotR6::keys(handle), expected);
        let cache = SidecarSlotR6::cache(handle).expect("cache was set");
        assert_eq!(cache.len(), 16);
        assert_eq!(cache.get_index::<i32>(0).unwrap(), Some(i));
    }

    // Clone: the slot values are shared; a write replaces one side's slot.
    let mut copy = ExternalPtr::clone(&handles[3]);
    churn();
    assert_eq!(SidecarSlotR6::keys(&copy), SidecarSlotR6::keys(&handles[3]));
    SidecarSlotR6::set_keys(&mut copy, vec![-1]);
    assert_eq!(SidecarSlotR6::keys(&copy), vec![-1]);
    assert_eq!(SidecarSlotR6::keys(&handles[3]), vec![1, 2, 3, 4, 103]);

    // `clone_from`: the target reads the source's values afterwards.
    let mut target = ExternalPtr::new(SidecarSlotR6::new(1));
    target.clone_from(&handles[4]);
    churn();
    assert_eq!(target.borrow().n, 5);
    assert_eq!(SidecarSlotR6::keys(&target), vec![1, 2, 3, 4, 5, 104]);
    SidecarSlotR6::set_keys(&mut target, vec![0]);
    assert_eq!(SidecarSlotR6::keys(&handles[4]), vec![1, 2, 3, 4, 5, 104]);

    // Swap the Rust values of two pointers: the sidecar values stay put.
    let (first, rest) = handles.split_at_mut(1);
    std::mem::swap(&mut *first[0].borrow_mut(), &mut *rest[0].borrow_mut());
    churn();
    assert_eq!(first[0].borrow().n, 2);
    assert_eq!(SidecarSlotR6::keys(&first[0]), vec![1, 100]);
    assert_eq!(rest[0].borrow().n, 1);
    assert_eq!(SidecarSlotR6::keys(&rest[0]), vec![1, 2, 101]);

    // Swap, then `into_inner` with nothing in between, then wrap again: the
    // values of the pointer being consumed travel with the struct it held
    // (the swap bug of #1856).
    let (front, back) = handles.split_at_mut(7);
    std::mem::swap(&mut *front[6].borrow_mut(), &mut *back[0].borrow_mut());
    let value = ExternalPtr::into_inner(handles.pop().expect("eight handles"));
    assert_eq!(value.n, 7);
    // Only the pending fields root their R views here (#1961, #1971).
    // A clone must retain those roots even after the extracted value drops.
    let copy = value.clone();
    drop(value);
    churn();
    let back = ExternalPtr::new(copy);
    churn();
    assert_eq!(back.borrow().n, 7);
    assert_eq!(
        SidecarSlotR6::keys(&back),
        vec![1, 2, 3, 4, 5, 6, 7, 8, 107]
    );
    assert_eq!(
        SidecarSlotR6::cache(&back)
            .expect("cache travels")
            .get_index::<i32>(0)
            .unwrap(),
        Some(7)
    );

    // The by-value receiver path: take, rebuild, write back. The slots stay
    // in the pointer across the call; the write-back flushes what the method
    // set with `Sidecar::new`.
    let keep = ExternalPtr::new(SidecarSlotR6::new(3));
    let sexp = keep.as_sexp();
    let mut erased = unsafe { ErasedExternalPtr::from_sexp(sexp) };
    let taken = erased
        .take_for_consuming::<SidecarSlotR6>()
        .expect("the slot holds a SidecarSlotR6");
    assert_eq!(taken.n, 3);
    erased.restore_after_consuming::<SidecarSlotR6>(taken.rebuilt(9));
    churn();
    // The original handle follows the same R object's replacement value.
    assert_eq!(keep.borrow().n, 12);
    assert_eq!(SidecarSlotR6::keys(&keep), vec![1, 2, 3]);
    assert_eq!(SidecarSlotR6::r_label(&keep), "fresh");
    assert_eq!(
        SidecarSlotR6::cache(&keep)
            .expect("the write-back flushed the cache")
            .get_index::<i32>(0)
            .unwrap(),
        Some(9)
    );
    drop(keep);

    // A `Sidecar<SEXP>` read back from the R side of the fence.
    let mut env = rdata_sidecar_env_new(1, 1.0, true, String::from("x"));
    let payload: Vec<i32> = (0..32).collect();
    SidecarEnv::set_raw_slot(&mut env, payload.into_sexp());
    churn();
    let raw: Vec<i32> =
        TryFromSexp::try_from_sexp(SidecarEnv::raw_slot(&env)).expect("an integer vector");
    assert_eq!(raw, (0..32).collect::<Vec<i32>>());
}
// endregion

// region: Module registration
// endregion
