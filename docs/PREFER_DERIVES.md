# Prefer* Derives Guide

How to control which R representation a Rust type uses when returned from
`#[miniextendr]` functions.

## The Problem

A Rust struct might implement several conversion traits: `IntoList`, `TypedExternal`
(from `#[derive(ExternalPtr)]`), `DataFrameRow`. When you return it from a function,
which conversion does `IntoR` use?

```rust
#[derive(IntoList, ExternalPtr)]
pub struct Point { x: f64, y: f64 }

#[miniextendr]
pub fn get_point() -> Point {
    Point { x: 1.0, y: 2.0 }
    // Does this return a list or an ExternalPtr?
}
```

A type has at most one `IntoR` impl, and the answer is whichever derive wrote it.
`#[derive(ExternalPtr)]` writes one, so `get_point()` returns an external pointer.
`IntoList` writes none: with `#[derive(IntoList)]` alone, returning `Point` does
not compile. Prefer* derives write the `IntoR` impl for the representation you
choose.

## The Prefer Derives

| Derive | Routes `IntoR` Through | Needs | R Result |
|--------|----------------------|-------|----------|
| `PreferList` | `IntoList::into_list` | `IntoList` | Named list |
| `PreferExternalPtr` | `ExternalPtr::new()` | a hand-written `TypedExternal` | External pointer |
| `PreferRNativeType` | `AsRNative` | `RNativeType` (so `Copy`) | Native R vector |
| `PreferVctrs` (`vctrs` feature) | `IntoVctrs::into_vctrs` | `#[derive(Vctrs)]` | vctrs object |

Each derive writes the type's `IntoR` impl and nothing else. There are no marker
traits to bound on: a type's representation default is just the `IntoR` impl
the derive wrote.

## Usage

### PreferList

Return struct as an R named list:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{IntoList, PreferList, TryFromList, miniextendr};

#[derive(IntoList, TryFromList, PreferList)]
pub struct Config {
    pub name: String,
    pub value: f64,
    pub enabled: bool,
}

#[miniextendr]
pub fn default_config() -> Config {
    Config { name: "default".into(), value: 1.0, enabled: true }
}
// R: list(name = "default", value = 1.0, enabled = TRUE)
```

Requires: `IntoList` (the generated `IntoR` calls `into_list`). Add
`TryFromList` to generate `TryFrom<List>` and read a `Config` with
`Config::try_from(list)` or `list.try_into()`.

### Returning data frames

`#[derive(DataFrameRow)]` generates a `{Row}DataFrame` companion that already
converts to a data.frame. Return that companion, a `DataFrame`, or wrap
rows in `AsDataFrame`:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{AsDataFrame, DataFrame, DataFrameRow, IntoDataFrame, miniextendr};

#[derive(DataFrameRow)]
pub struct Measurement {
    pub time: f64,
    pub value: f64,
}

#[miniextendr]
pub fn measurements() -> DataFrame {
    vec![Measurement { time: 0.0, value: 1.5 }].into_dataframe().unwrap()
}

#[miniextendr]
pub fn measurements_wrapped() -> AsDataFrame<Vec<Measurement>> {
    AsDataFrame(vec![Measurement { time: 0.0, value: 1.5 }])
}
```

See [DATAFRAME.md](DATAFRAME.md) for the row-type derive.

### PreferExternalPtr

`#[derive(ExternalPtr)]` already writes an `IntoR` that returns an external
pointer, so it needs no `PreferExternalPtr` (adding one is a conflicting-impl
error). `PreferExternalPtr` is for a type whose `TypedExternal` impl you write
by hand:

<!-- docs-examples-check -->
```rust
use miniextendr_api::externalptr::TypedExternal;
use miniextendr_api::{PreferExternalPtr, miniextendr};

#[derive(PreferExternalPtr)]
pub struct Engine {
    state: Vec<f64>,
}

impl TypedExternal for Engine {
    const TYPE_NAME: &'static str = "Engine";
    const TYPE_NAME_CSTR: &'static [u8] = b"Engine\0";
    const TYPE_ID_CSTR: &'static [u8] = concat!(module_path!(), "::Engine\0").as_bytes();
}

#[miniextendr]
pub fn create_engine() -> Engine {
    Engine { state: vec![0.0; 100] }
}
// R: <externalptr> (opaque, accessed via methods)
```

### PreferRNativeType

Return struct as a native R scalar (for newtype wrappers; `RNativeType`
requires `Copy`):

<!-- docs-examples-check -->
```rust
use miniextendr_api::{PreferRNativeType, RNativeType, miniextendr};

#[repr(transparent)]
#[derive(Clone, Copy, RNativeType, PreferRNativeType)]
pub struct Meters(f64);

#[miniextendr]
pub fn distance() -> Meters {
    Meters(42.0)
}
// R: 42.0 (numeric scalar)
```

## Function-Level Override: `prefer = "..."`

Instead of deriving a Prefer* on the type, you can override per-function:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{ExternalPtr, IntoList, miniextendr};

#[derive(IntoList, ExternalPtr)]
pub struct Point { x: f64, y: f64 }

#[miniextendr(prefer = "list")]
pub fn point_as_list() -> Point {
    Point { x: 1.0, y: 2.0 }
}
// R: list(x = 1.0, y = 2.0)

#[miniextendr(prefer = "externalptr")]
pub fn point_as_ptr() -> Point {
    Point { x: 1.0, y: 2.0 }
}
// R: <externalptr>
```

| Value | R representation | Conversion |
|-------|------------------|------------|
| `"list"` | List | `IntoList` |
| `"dataframe"` | Data frame | `IntoDataFrame` |
| `"externalptr"` | External pointer | `ExternalPtr::new()` |
| `"vector"` / `"native"` | Native scalar | `RNativeType` |
| `"named_list"` | Named list | Collect name/value pairs into `NamedList` |
| `"named_vector"` | Named atomic vector | Write pairs through `NamedVector` |
| `"lazy"` | ALTREP vector or data frame with lazy columns | `IntoLazy` |
| `"auto"` | Default representation | Normal return handling |

An explicit choice other than `"auto"` also works on an inherent method or on
one outer `Option<T>` or `Result<T, E>`. It converts `Some(value)` or `Ok(value)`
and returns `NULL` for `None` or `Err(())`. Other errors follow the usual R error
path. This is different from letting `Option<i32>` use its default conversion,
where `None` is `NA_integer_`.

For example, the Rust caller can use the rows directly. Only the R wrapper
builds a data frame:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{DataFrameRow, miniextendr};

#[derive(DataFrameRow)]
pub struct Reading { pub id: i32 }

#[miniextendr(prefer = "dataframe")]
pub fn readings(n: i32) -> Result<Vec<Reading>, String> {
    if n < 0 { return Err("negative count".into()); }
    Ok((0..n).map(|id| Reading { id }).collect())
}
```

The preference changes only this export, not the type's default conversion.
Use `AsDataFrame(rows)` if the Rust value itself needs to carry the conversion
choice, or `rows.into_dataframe()?` to build a rooted frame immediately.

## Via `#[miniextendr]` on Structs

On a struct, `prefer = "..."` selects what `#[miniextendr]` generates:

| Attribute | Generates |
|-----------|-----------|
| `prefer = "list"` | Same as `#[miniextendr(list)]`: `IntoList` + `TryFromList` + `PreferList` + `TryFromSexp` |
| `prefer = "dataframe"` | Same as `#[miniextendr(dataframe)]`: `DataFrameRow` |
| `prefer = "externalptr"` | Same as the default: `ExternalPtr` |
| `prefer = "native"` | `ExternalPtr` with `#[externalptr(no_into_r)]`, plus `PreferRNativeType` |

`prefer = "native"` still needs `RNativeType`, so it only fits a
`#[repr(transparent)]` newtype over a native type:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RNativeType, miniextendr};

#[miniextendr(prefer = "list")]
pub struct Config { pub name: String, pub value: f64 }
// Generates: IntoList + TryFromList + PreferList + TryFromSexp

#[miniextendr(prefer = "native")]
#[repr(transparent)]
#[derive(Clone, Copy, RNativeType)]
pub struct Meters(f64);
// Generates: ExternalPtr + #[externalptr(no_into_r)] + PreferRNativeType
```

## Conflicts

You cannot derive two Prefer* derives on the same type. They would both try to
implement `IntoR`, causing a conflict:

```rust
// ERROR: conflicting IntoR implementations
#[derive(PreferList, PreferExternalPtr)]
pub struct Bad { x: f64 }
```

Alongside the conflicting-impl error, rustc reports a duplicate definition named
`__miniextendr_conflicting_Prefer_derives__keep_ONE_or_use_call_site_As_wrappers`,
which names the fix.

Similarly, `#[derive(ExternalPtr)]` generates its own `IntoR` impl, so it
conflicts with `PreferList` unless `#[externalptr(no_into_r)]` leaves that impl
out:

```rust
// ERROR: ExternalPtr already implements IntoR
#[derive(ExternalPtr, PreferList)]
pub struct AlsoBad { x: f64 }

// OK: the list is the default return; `AsExternalPtr` still gives the pointer
#[derive(ExternalPtr, IntoList, PreferList)]
#[externalptr(no_into_r)]
pub struct Fine { x: f64 }
```

Use the function-level `prefer = "..."` override, or a call-site wrapper
(`AsList`, `AsExternalPtr`, `AsDataFrame`), when you need different
representations for the same type in different contexts.

## See Also

- [MINIEXTENDR_ATTRIBUTE.md](MINIEXTENDR_ATTRIBUTE.md): `prefer` attribute reference
- [TYPE_CONVERSIONS.md](TYPE_CONVERSIONS.md): IntoR trait and conversion system
- [DATAFRAME.md](DATAFRAME.md): DataFrame conversion patterns
