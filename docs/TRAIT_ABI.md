# Trait ABI

The trait ABI lets R (and other packages) call Rust trait methods without knowing the concrete Rust type at compile time. It does this by storing a tiny "header + vtable" next to the object and using R external pointers to carry it around.

## R names on trait implementations

An annotated implementation inherits `#[miniextendr(r_name = "...")]` and
`#[miniextendr(skip)]` from the trait declaration. This also applies to impls
with method bodies, generic traits and traits with associated types. A dotted
R name such as `r_name = "is.ready"` works even on an empty impl. An
explicit `r_name` on an impl method overrides the inherited R name; a method
skipped by the declaration stays skipped. Other method options and parameter
attributes belong to explicit implementation methods. The declaration's docs
document every method that has none of its own: an omitted default method, of
a generic trait or not, a method an empty impl registers
(`impl RDebug for Point {}` documents `debug_str()` with `RDebug`'s docs), and
an implementation method written without a doc comment. A method the impl
documents keeps its own docs. Declaration docs are the trait's rustdoc, so
their `[...]` links lose their brackets on the R page whatever the
implementing crate's `roxygen_prose_links`: a bracket there names a Rust item
or is plain text.

Every implementation takes the declaration's parameter names, so a trait
method has the same R formals and argument errors in every package that
implements it. With `fn scale(&self, factor: f64)` declared and
`fn scale(&self, k: f64)` implemented, the wrapper's formal is `factor`:
`obj$Scale$scale(factor = 2)` works, `k = 2` is an unused argument, and
argument errors say `'factor'` from the impl's wrapper and through the vtable.
A pattern such as `_` gets the zero-based name `arg<i>` in every implementation.
If a declared parameter already uses that R name, the generated name gains
trailing underscores until it is distinct. For `fn total(&self, _: i32, arg0: &Values)` with
`type Values = [i32]`,
the formals are `arg0_` and `arg0`. The declaration's `coerce(arg0)` applies
to the slice even if an impl writes `arg0: i32, _: &[i32]`.
The impl's body keeps its own names; the wrappers call it
positionally. Method options and docs may name a parameter either way:
`defaults(k = "2")`, `no_na(k)` and `@param k` apply to `factor`, and the
generated `@param` tag says `factor`. Naming one parameter both ways is an
error, and so is the impl's name in R code the wrapper runs (`r_entry`,
`r_post_checks`, `r_on_exit`, a `defaults(...)` value), where only `factor`
is bound.

The declaration supplies this metadata through a hidden macro re-exported
under the trait's name, in Rust's macro namespace. Implementers do not need
to import or invoke that macro separately. The defining module path, a
crate-root re-export and an imported or renamed trait all work. Renaming an
import keeps the original trait's R namespace and ABI tag. The trait's name
is taken in the macro namespace as well, so a macro or derive of the same name
can't sit in the trait's module. `#[miniextendr]` on an impl of a trait without
`#[miniextendr]` fails with "cannot find macro" at the trait's name. An empty
impl, `#[miniextendr] impl Trait for T {}`, registers the type's own Rust impl
of the trait, default methods included. It works for any non-generic trait
without associated types, one defined in the implementing crate as well.

The declaration supplies the exact `repr(C)` vtable field order and callback
types. An impl emits its own layout with those fields and registers it under
the declaration's fingerprint, so it never guesses paths to `TAG_*`, a
vtable type or a builder next to the imported name. Non-generic shims are
hidden associated methods with `Self: Sized`: they retain declaration-local
type resolution and default methods without preventing `dyn Trait`. Generic
traits retain concrete shims. Required methods supply their signatures in the
impl; omitted defaults supply theirs through the declaration metadata, with
the impl's concrete type/const arguments substituted. Omitted generic arguments
use the declaration's defaults, and `Self::Item` resolves through the concrete
trait impl. Both ABI callbacks and R wrappers call the original Rust default;
no default body is copied into the impl. Explicit overrides keep their own
signature, body and wrapper options. Static defaults get R wrappers too.
The exported vtable name includes the implementing crate, trait and concrete
type. Two module-local types with the same name can therefore claim the same
vtable for a trait. Rust reports both impls during compilation; give one type
or trait a distinct name. An import alias retains the declaration's name.

Inherited defaults and empty annotated impls infer argument types from the
concrete trait method. Private declaration-local aliases therefore need no
imports in the impl module, even across crates or when that module defines a
conflicting alias. The copied signature still describes the R-facing shape and
picks the conversion path (strict and coercing reads, rooted borrows);
only the type each conversion produces comes from the inferred concrete type,
native-borrow metadata included. The signature helper neither calls the method
nor constructs argument values, and adds no conversion bounds to the trait
itself.

A trait method must be safe unless the declaration marks it
`#[miniextendr(skip)]`: a skipped method gets no vtable slot or R wrapper, so
it may be `unsafe`, and an annotated impl inherits the `skip`. The declaration
rejects any other `unsafe fn` (see
[`unsafe fn`](MINIEXTENDR_ATTRIBUTE.md#unsafe-fn)), so no vtable shim,
inherited-default wrapper or empty impl ever calls one.

Argument conversion failures from either shim path carry `kind = "conversion"`,
`param` (the declaration's parameter name), and `rust_type`. Renamed or ignored
bindings in an implementation do not change those parameter names or
native-alias diagnostics. Custom `RConditionData` messages, classes and fields
survive the View round trip; the outer wrapper supplies the consumer's call.

An argument error takes the `conversion_error_class` of the package that
implements the method, on every path: the impl's own `.Call` wrapper, a call
through the vtable from another package, and an `arg_error!` in the
implementation. A shim reads it when a conversion fails
(`trait_abi::conversion_error_class()`), and `with_r_unwind_protect_shim` puts
it in place of `arg_error!`'s class marker. Neither the declaring crate's
classes nor the calling package's appear. This works because the shim runs in
the implementing package's shared object: a declaration's shims are
monomorphised for the implementing type there, a generic trait's shims are
written at the impl, and every package links its own copy of
`miniextendr-api`, whose registry holds the classes its `miniextendr_init!`
registered.

## Key Concepts

### Type Tags (`mx_tag`)

A 128-bit identifier used to query an object's interfaces. Generated trait tags
hash a versioned signature description: the trait name and every exported
instance method in declaration order, including its Rust and R names, receiver
convention, argument types and return type. Adding, removing or reordering a
method changes the tag, as does changing a signature. An incompatible consumer
gets a failed query before it can read a vtable slot. Old name-only tags also
fail to match; rebuild both packages after upgrading the ABI generator.

Package and module paths are excluded so independently compiled declarations of
the same interface agree. Docs, argument variable names, default bodies, static
methods and skipped methods do not affect the tag. Types are compared by their
parsed token spelling, independent of source whitespace. This is a syntactic
interface contract, not Rust type identity: packages must use the same spelling
and agree on what imported names, aliases and associated types mean. An alias
and its expanded type can conservatively produce different tags.

Concrete type tags are separate from these trait interface tags. A concrete tag
hashes the type's `TypedExternal::TYPE_ID_CSTR`. `#[derive(ExternalPtr)]` puts it
in an inherent `Type::__MX_CONCRETE_TAG`, which the erased object it builds and
every `#[miniextendr]` trait impl's dispatch row read, so an impl finds its type
from any module of the package, not only the one with the derive (#2440). An
impl on a type without the derive (a vctrs class, say) has no erased object to
match, and its row carries no tag.

### Erased Header (`mx_erased`)

A tiny header that points to a base vtable. This is the common prefix of all type-erased objects:

```c
typedef struct mx_erased {
    const mx_base_vtable *base;
} mx_erased;
```

### Base Vtable (`mx_base_vtable`)

Every erased object has a base vtable with:
- `drop`: Destructor for cleanup when R garbage collects the object
- `concrete_tag`: Type tag for downcasting to the concrete type
- `query`: Function that returns trait vtables by tag
- `data_offset`: Byte offset of the stored data from the start of the wrapper

```c
typedef struct mx_base_vtable {
    void (*drop)(mx_erased *ptr);
    mx_tag concrete_tag;
    const void *(*query)(mx_erased *ptr, mx_tag trait_tag);
    size_t data_offset;
} mx_base_vtable;
```

### Trait Vtables

Each trait gets its own vtable with function pointers for each method. Ordinary
receivers use `mx_meth`; explicit `ExternalPtrRef` / `ExternalPtrMut` receivers
use `mx_owner_meth`, whose owner must stay rooted for the entire call:

```c
typedef SEXP (*mx_meth)(void *data, int argc, const SEXP *argv);
typedef SEXP (*mx_owner_meth)(void *data, SEXP owner, int argc, const SEXP *argv);
```

## How It Works

### 1. Compile Time

The `#[miniextendr]` macro on a trait generates:
- Tag constant (`TAG_Counter`)
- Vtable struct (`CounterVTable`)
- View struct (`CounterView`) for calling methods
- Method shims that convert between R and Rust types

```rust
#[miniextendr]
pub trait Counter {
    fn value(&self) -> i32;
    fn increment(&mut self);
}
```

### 2. Object Creation

When you create an object for trait dispatch, a wrapper struct is allocated with `mx_erased` at the front and the real Rust data after it:

```rust
#[repr(C)]
struct __MxWrapperMyCounter {
    erased: mx_erased,  // Must be first
    data: RefCell<MyCounter>,
}
```

The data pointer a View carries points at that `RefCell`. Only the producer's
shims look behind it; a View passes it through unread.

### 3. Packaging with `mx_wrap`

`mx_wrap` turns `*mut mx_erased` into an R external pointer (`EXTPTRSXP`). The finalizer uses the base vtable's `drop` function to clean up when garbage collected.

```rust
// In a constructor
let wrapper = Box::new(__MxWrapperMyCounter {
    erased: mx_erased { base: &__MX_BASE_VTABLE_MyCounter },
    data: RefCell::new(my_counter),
});
let sexp = unsafe { mx_wrap(Box::into_raw(wrapper) as *mut mx_erased) };
```

A derived type with sidecars or a serde snapshot exposes an initializer
through its base `query`. Once `mx_wrap` has rooted the owner and registered
its finalizer, the initializer allocates a protection list. The type ID and
user slot come first, followed by any sidecar fields and finally the optional
snapshot carrier. Types with neither feature allocate no list. Pending values
stay rooted from `Sidecar::new` until they reach their slots. Root the result
of `mx_wrap` before allocating.

The Rust allocation remains an `ErasedObject<T>`. A trait method needing its sidecar owner takes
`self: ExternalPtrRef<'_, Self>` or `self: ExternalPtrMut<'_, Self>` on a trait
bounded by `TypedExternal`. Its shim constructs a borrowed handle from the
checked data pointer and caller-rooted owner after argument alias preflight.
Generated sidecar accessors accept the borrowed handles. Plain `&T` methods
still carry no owner implicitly.

The View passes its retained owner only to these methods. A raw Rust-owned
View constructed with `from_raw_parts(..., None)` refuses an owner-receiver
method before dispatch. Traits containing owner receivers have distinct tags
from otherwise same-named plain-receiver declarations, since their vtable
fields have different signatures. The base-vtable layout does not change.

#### Saved trait objects

With the producer's `serde` feature enabled, a derived type implementing
`Serialize + DeserializeOwned` can travel through `saveRDS()` and `readRDS()`
in an erased handle. R loads the producer package to decode its ALTREP
carrier. A consumer can make the first call, even without the serde feature.

That first `mx_get` or `mx_query` can allocate. Keep the owner rooted.
The producer rebuilds the allocation, sidecar slots and finalizer with
its current vtable. Aliases in the same save see the same mutations.
A save before the first lookup keeps the original state. A later save
captures the updated value. The file contains no Rust addresses.

If decoding fails, or the save has no carrier, `mx_get` and `mx_query`
return null and `TraitView::try_from_sexp` returns `None`. This includes
saves using R serialization version 2. See [the snapshot and its
limits](EXTERNALPTR.md) for the value encoding.

### 4. Dispatch with `mx_query`

When you want to call a trait method, `mx_query(sexp, TAG_<Trait>)` asks the object for the trait vtable:

```rust
// Get the Counter vtable for this object
let vtable = mx_query(sexp, TAG_Counter);
if vtable.is_null() {
    // Object doesn't implement Counter
}
```

### 5. Method Call

If the vtable exists, the generated shim converts R args, calls the Rust method, and converts the result back to R:

```rust
// CounterView holds the data and vtable pointers and roots `sexp`
let mut view = unsafe { CounterView::try_from_sexp(sexp) }?;
let value = view.value();  // Calls through vtable
view.increment();
```

### View lifetime

A View made by `try_from_sexp` roots its receiver until the View drops, in the
same pool that owning `ExternalPtr` handles use. A View can therefore outlive
the `.Call` argument or `PROTECT` that held the receiver when it was made, and
the object's finalizer cannot drop the Rust value while a View still points
at it. Views drop in any order. The pointers live in the runtime's private
`TraitViewData`, so a View can only be built through the unsafe
`TraitView::from_raw_parts`. `from_raw_parts(data, vtable, None)` roots
nothing; its caller must keep `data` alive while the View exists.

Rooting keeps the receiver alive. Borrows are the producer's: each shim
borrows the object's `RefCell` before it makes a reference, shared for `&self`
and exclusive for `&mut self` or an `ExternalPtrMut` receiver, and holds the
borrow until the result is converted. A call that conflicts with one still
running on the same object, whether it comes through a View, a generated
method or a field accessor, raises a `miniextendr_borrow_conflict` error. A
View never reads the data, so a consumer needs no part in this.

### Argument types

The View converts each argument to R with `IntoR`, and the shim reads it back
with `TryFromSexp`, so a trait-method parameter type needs both. `Missing<T>`
crosses as R's missing-argument sentinel when absent. The reading markers
(`AsNumeric`, `AsNumericVec`, `AsInteger`, `AsIntegerVec`, `AsCharacter`, `AsCharacterVec`) cross as their
inner value, and `AsFromStr<T>` / `AsFromStrVec<T>` as their `Display` text.
The borrowed views `StrVec<'_>` and `RCow<'_, T>` have no `TryFromSexp`: the
shim binds each to a local copy of its argument slot, so the implementation
sees it for the call only. A View reads the result from a bare SEXP, so
the return converter must satisfy `TryFromSexp<Access: RawReadable>`.
Return an owned `String` or `Vec<T>` when the result should outlive the call.
Parameter checks such as `no_na`, `inherits` and `not_inherits` run in the implementing
method's R-facing wrappers: they check R arguments, not the typed values a
View caller passes.

A `&Self` / `&mut Self` parameter is borrowed by the shim like the receiver,
after the check that refuses its aliasing the receiver or another such
parameter mutably, and the method gets a plain reference. An
`ExternalPtr<T>` parameter arrives as a handle the shim doesn't borrow; the
method reads it with `borrow()` / `borrow_mut()` (`EXTERNALPTR.md`,
"Arguments").

A borrowed external value, `&T` / `&mut T` for a `TypedExternal` `T` other
than `Self`, the views `ExternalPtrRef<'_, T>` / `ExternalPtrMut<'_, T>`, a
`Vec` of one of these (every element of an R list), or an `Option` of one, is
borrowed by the shim for the call, as an inherent
method's wrapper borrows it (`EXTERNALPTR.md`, "Arguments"; #2134): after the
alias checks, exclusively for `&mut T` / `ExternalPtrMut`, and a conflict
with a running call, the receiver's own borrow included, is a
`miniextendr_borrow_conflict` error. A Rust reference carries no R object, so
the View takes the parameter as the object itself, a `SEXP` (the list for a
`Vec`, `NULL` for an `Option`'s `None`), and the shim converts it: an object of another type is
the argument's conversion error, with `e$param`. The type check is the
producer's `Any` downcast, so the object must be one the implementing package
made (`EXTERNALPTR.md`, "Concrete Type Safety and Cross-Package Dispatch").

[`Quoted` and `Quosure`](QUOTED_ARGUMENTS.md) cross as the original capture
list and quosure respectively. A View accepts the same marker as the Rust
method, roots the captured R object alongside the other arguments and
keeps it alive through the call. The receiving shim borrows it for that
call. `Missing<Quoted>` and `Missing<Quosure>` forward an omission as the
missing-argument sentinel. Each package with an R wrapper taking a
`Quosure` needs `rlang` in `Imports`.

A `&Dots` parameter is the method's `...`. An impl's R wrapper passes
`list(...)` as for an inherent method; the View passes the list its `Dots`
holds (`dots.inner`), so a View caller builds `Dots { inner: list }` or passes
`&Dots::empty()`. `LazyDots` stays refused: its frame is no value that can
cross.

An impl method can check its R wrapper's `...` with
`#[miniextendr(dots = empty)]` or
`#[miniextendr(dots = empty(allow = ["verbose"], class = "pkg_unused"))]`.
For example, an S3 method can reject a misspelt argument in the generic's
dispatch `...` before calling Rust. An explicit `&Dots` still receives
`list(...)` after the check. A View calls the vtable directly and bypasses
the R wrapper's checks. See [Refusing unused arguments](DOTS_TYPED_LIST.md#refusing-unused-arguments-the-dots-role).

The macro tells an external `&T` from a reference that converts through its
own `TryFromSexp` by the type as written, and can't see through an alias
(`type Values = [i32]`). Use `#[miniextendr(coerce)] values: &Values` on
the parameter or `#[miniextendr(coerce(values))]` on the declaration's
method (#2110). The View converts it with `IntoR` like any value, and
every impl, inherited defaults included, reads it
back with `TryFromSexp`. The option is part of the ABI tag, and the impls take
it from the declaration.

A trait method takes no `&RngGuard` (a compile error): the guard is no R value,
so it can't cross. Draw inside `with_rng(|rng| ...)` in the body (`RNG.md`,
"Trait Methods"; #2196).

### Failures

The shim is the only check a caller that skips the View gets, so it checks
its arguments itself. It first checks the argument count. Then, like a
generated C wrapper, it refuses arguments that borrow the same R vector when
at least one borrow is mutable, before it converts any of them. A wrong
count, an aliased borrow, a failed conversion and a panic in the method all
come back from the shim as a tagged condition. The View re-panics with it, so
a `#[miniextendr]` caller raises it as an R condition with its `rust_*`
classes. None of them raises a bare R error, so Rust values on either side of
the call are dropped normally.

An R exit that starts in the method leaves the shim as R raised it: an R error
or a restart from R code the method evaluates with `eval_with_handlers`, or a
queued warning that an exiting handler (`tryCatch(warning = )`) catches as the
shim signals it. The shim drops the method's Rust values, then resumes the exit
with `R_ContinueUnwind`. Inside a miniextendr boundary (a `#[miniextendr]`
function body, a trait shim, a guarded callback) the View calls the shim under
`call_unwinding`, which stops that jump at the View. The jump becomes a Rust
unwind through the caller's frames, so their values drop as well, and the
caller's boundary resumes it, so the R caller sees the exit unchanged (#1507).
Outside a boundary nothing could resume it, so the View calls the shim
directly, and the jump passes over the calling frames. Inside a boundary, a
View call takes the thread's spare continuation token and puts it back when the
shim returns, so it allocates nothing. A nested call, or the first one after an
R exit (which keeps its token until the boundary resumes it), makes a token
with `R_MakeUnwindCont`.

### R exits in webR

Both method pointer types and their generated shims use Rust’s
`extern "C-unwind"` ABI. The C signatures and vtable layout stay the same.
Rebuild both packages together. In webR, `R_ContinueUnwind` sends a
WebAssembly exception through the shim. A non-unwinding Rust function would
trap before the caller could catch it. The webR smoke test catches a warning
as the implementing shim signals it and then calls the View again (#1377).

The base vtable has a different contract. Its query only reads registered
tags and pointers. Its destructor runs in a finalizer, where a user `Drop`
must return normally. A panic there aborts the process. A destructor must
also avoid R calls that can jump out of the finalizer.

## Multiple Traits Per Type

A single type can implement multiple traits. All are automatically registered via `#[miniextendr]`:

```rust
#[miniextendr]
pub trait Counter {
    fn value(&self) -> i32;
    fn increment(&mut self);
}

#[miniextendr]
pub trait Resettable {
    fn reset(&mut self);
}

pub struct MyCounter { value: i32 }

#[miniextendr]
impl Counter for MyCounter {
    fn value(&self) -> i32 { self.value }
    fn increment(&mut self) { self.value += 1; }
}

#[miniextendr]
impl Resettable for MyCounter {
    fn reset(&mut self) { self.value = 0; }
}

// Registration is automatic via #[miniextendr].
```

The framework groups trait impls by concrete type. `MyCounter` gets a single wrapper with a query function that handles both traits:

```rust
unsafe extern "C" fn __mx_query_mycounter(
    _ptr: *mut mx_erased,
    trait_tag: mx_tag,
) -> *const c_void {
    if trait_tag == TAG_Counter {
        return &__VTABLE_mypkg_Counter_FOR_MyCounter as *const _;
    }
    if trait_tag == TAG_Resettable {
        return &__VTABLE_mypkg_Resettable_FOR_MyCounter as *const _;
    }
    std::ptr::null()
}
```

From R or consumer packages, both views work on the same object:

```rust
// Get Counter view
let mut counter_view = unsafe { CounterView::try_from_sexp(sexp) }?;
counter_view.increment();

// Get Resettable view from same object
let mut reset_view = unsafe { ResettableView::try_from_sexp(sexp) }?;
reset_view.reset();
```

## Cross-Package Usage

The trait ABI enables cross-package dispatch where:
- **Producer package**: Defines traits and concrete types
- **Consumer package**: Uses trait views without knowing concrete types

### Architecture

```text
Every package (rpkg, producer.pkg, consumer.pkg, ...)
────────────────────────────────────────────────────
mx_abi.rs (compiled into each package's staticlib via miniextendr-api)
  mx_abi_register(pkg_name)          ← called by package_init() via miniextendr_init!
    get_tag()                        ← Rf_install("miniextendr::mx_erased")
    R_RegisterCCallable(...)         ← registers for cross-package use
  mx_wrap() / mx_get() / mx_query() ← linked directly via extern "C"
```

- Each package includes `mx_abi.rs` from miniextendr-api (compiled into the Rust staticlib)
- Rust calls `mx_wrap`/`mx_get`/`mx_query` directly (no `R_GetCCallable` indirection)
- Cross-package dispatch works because all packages share the same `Rf_install("miniextendr::mx_erased")` tag symbol

### C consumers

Include `<mx_abi.h>` from the producer package and load its namespace before
calling `R_GetCCallable()` with the producer's package name and `"mx_wrap"`,
`"mx_get"` or `"mx_query"`. Package initialization handles registration in Rust.
The method shim receives the pointer at `data_offset`. Only the producer can
interpret its storage.

After installing `rpkg`, run `Rscript rpkg/dev/test-mx-abi.R` from the repository
root. It compiles a C consumer against the installed header, exercises both
method signatures and verifies that R finalizes the wrapped object once.

### Requirements

1. **Use `miniextendr_init!` in lib.rs**: This calls `package_init()` which includes `mx_abi_register()` automatically.

```rust
// lib.rs
miniextendr_api::miniextendr_init!(mypkg);
```

2. **Main thread only**: All trait ABI operations must happen on R's main thread (which is where `.Call` runs).

3. **Null checks**: If a type doesn't implement a trait, `mx_query` returns null. The generated `TraitView::try_from_sexp` handles this gracefully.

## Source Files

- `miniextendr-api/src/trait_abi.rs` - Core types and traits
- `miniextendr-api/src/trait_abi/view_data.rs` - `TraitViewData`, a View's pointers and receiver root
- `miniextendr-api/src/trait_abi/ccall.rs` - C-callable wrappers and init
- `miniextendr-api/src/abi.rs` - FFI-compatible struct definitions
- `miniextendr-api/src/mx_abi.rs` - Rust implementation of mx_wrap/mx_get/mx_query
- `rpkg/inst/include/mx_abi.h` - C header for consumer packages
