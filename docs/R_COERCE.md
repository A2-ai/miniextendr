# `as.<class>()` Coercion Methods

R converts objects with generics such as `as.character()`, `as.list()` and
`as.data.frame()`. A Rust type with an R class can have a method for each of
them, written in one of two forms.

## The two forms

The attribute, on a method of the class:

```rust
#[miniextendr(s3)]
impl Person {
    pub fn new(name: String, age: i32) -> Self {
        Self { name, age }
    }

    /// Name and age as text.
    #[miniextendr(as = "character")]
    pub fn as_character(&self) -> Result<String, RCoerceError> {
        Ok(format!("{} (age {})", self.name, self.age))
    }
}
```

The trait, in an impl of its own, next to the class's impl block without that
method:

```rust
#[miniextendr]
impl RCoerceCharacter for Person {
    /// Name and age as text.
    fn as_character(&self) -> Result<String, RCoerceError> {
        Ok(format!("{} (age {})", self.name, self.age))
    }
}
```

Both write the same R method, with the same help, export and errors. Only the
name of the `.Call` routine differs (it starts with your crate's name, `mypkg`
here):

```r
as.character.Person <- function(x, ...) {
  .Call(C_mypkg_Person__as_character, .call = sys.call(), x)
}
```

```r
as.character(new_person("Ada", 36L))
#> [1] "Ada (age 36)"
```

The traits and `RCoerceError` are in `miniextendr_api::prelude`, at the crate
root and in `miniextendr_api::r_coerce`.

| | Attribute | Trait |
|---|---|---|
| Where | In an `#[miniextendr]` impl block of the class | Its own impl, in any module or file |
| Options on the impl | Those of the class | `noexport`, `strict`, `no_strict`, `call = none`. The class's own impl block decides the class system, so a plain `#[miniextendr]` fits every class |
| Return type | Anything `#[miniextendr]` can return | `Result<T, RCoerceError>` for any such `T` |
| Further R arguments | Yes: `as.data.frame(x, row.names = NULL)` | No, the method takes `&self` alone |
| Ordinary method of the class | Also written: `as_character(x)` or `person$as_character()` | Not written, only the `as.<class>()` method |
| Rust code generic over the trait | Yes, if the method takes `&self` alone and returns `Result<T, RCoerceError>` | Yes |

Use one form per target. Both for one target is a compile error ("conflicting
implementations of trait `RCoerceCharacter`") when the attribute implements the
trait too, and otherwise an error when the package is installed, naming both
places.

An `RCoerce*` impl without `#[miniextendr]` is for Rust code only and writes
nothing in R.

## Targets

| `as = "..."` | Trait and method | R generic |
|---|---|---|
| `"data.frame"` | `RCoerceDataFrame::as_data_frame` | `as.data.frame()` |
| `"list"` | `RCoerceList::as_list` | `as.list()` |
| `"character"` | `RCoerceCharacter::as_character` | `as.character()` |
| `"numeric"` or `"double"` | `RCoerceNumeric::as_numeric` | `as.numeric()` and `as.double()` |
| `"integer"` | `RCoerceInteger::as_integer` | `as.integer()` |
| `"logical"` | `RCoerceLogical::as_logical` | `as.logical()` |
| `"matrix"` | `RCoerceMatrix::as_matrix` | `as.matrix()` |
| `"array"` | `RCoerceArray::as_array` | `as.array()` |
| `"vector"` | `RCoerceVector::as_vector` | `as.vector()` |
| `"Date"` | `RCoerceDate::as_date` | `as.Date()` |
| `"POSIXct"` | `RCoercePOSIXct::as_posixct` | `as.POSIXct()` |
| `"complex"` | `RCoerceComplex::as_complex` | `as.complex()` |
| `"raw"` | `RCoerceRaw::as_raw` | `as.raw()` |
| `"environment"` | `RCoerceEnvironment::as_environment` | `as.environment()` |
| `"function"` | `RCoerceFunction::as_function` | `as.function()` |
| `"ts"` | `RCoerceTs::as_ts` | `stats::as.ts()` |
| `"tibble"` | `RCoerceTibble::as_tibble` | `tibble::as_tibble()` |
| `"data.table"` | `RCoerceDataTable::as_data_table` | `data.table::as.data.table()` |

R uses one generic for `as.numeric()` and `as.double()`, so give a type only one
of those two.

There is no `"factor"`: base R's `as.factor()` is not a generic and never looks for
a method. Offer an ordinary method that returns the factor.

### Generics of other packages

The methods for `as.ts()`, `as_tibble()` and `as.data.table()` are registered
lazily, as `S3method(tibble::as_tibble, Person)`: R registers them when the
package with the generic loads, and your package loads without it. `R CMD check`
doesn't ask you to declare that package for the registration alone. Add it to
`Suggests` or `Imports` when your method or your tests use it, for example to
build the tibble. See
[Generics from a Suggests package](S3_METHODS.md#generics-from-a-suggests-package).

## Return types

The value is converted as any other return value is:

```rust
#[miniextendr]
impl RCoerceNumeric for Series {
    /// The values.
    fn as_numeric(&self) -> Result<Vec<f64>, RCoerceError> {
        Ok(self.values.clone())
    }
}

#[derive(Clone, DataFrameRow)]
pub struct Observation {
    day: i32,
    value: f64,
}

#[miniextendr]
impl RCoerceDataFrame for Series {
    /// One row per observation.
    fn as_data_frame(&self) -> Result<BuiltDataFrame, RCoerceError> {
        let rows: Vec<Observation> = self.observations.clone();
        rows.into_dataframe()
            .map_err(|e| RCoerceError::Custom(e.to_string()))
    }
}
```

`SEXP` and `List` work as well, for a value you build by hand.

R doesn't check what a method returns: `as.integer(x)` gives the user whatever
your method gives. Return the type that the generic names.

## Errors

An `Err(RCoerceError)` is an R error with the message of the variant:

```rust
// "cannot coerce Person to matrix"
Err(RCoerceError::NotSupported { from: "Person", to: "matrix" })

// "invalid data: columns have different lengths"
Err(RCoerceError::InvalidData { message: "columns have different lengths".into() })

// "precision loss: 300 doesn't fit in a byte"
Err(RCoerceError::PrecisionLoss { message: "300 doesn't fit in a byte".into() })

// "something went wrong"
Err("something went wrong".into())
```

With the attribute the error can be any type that `#[miniextendr]` accepts.

## Help and exports

The doc comment on the method is its help. The method is on the class's help
page unless it names another with `@rdname` or `@describeIn`, and it follows the
class: a `noexport` class keeps it out of `NAMESPACE`, and `@noRd` on the class
registers it without help. `#[miniextendr(noexport)]` or `@noRd` on a trait impl
does so for this one method. A method kept out of `NAMESPACE` carries
`@exportS3Method NULL`, so that roxygen2 doesn't report it as forgotten.

## Class systems

Both forms work with S3, env, R6, S4 and S7 classes.

The class attribute of an S7 object has the package in it, `mypkg::Person`, so
for an S7 class `NAMESPACE` gets a second entry under that name:
`S3method(as.character, "mypkg::Person", as.character.Person)`. An S7 subclass
written in R inherits the conversions of its parent, and its own win over them.

A vctrs class has neither form: its objects are R vectors that hold no Rust
value for `&self`. Write `vctrs::vec_cast()` methods for it, see
[VCTRS.md](VCTRS.md).

## In Rust code

The traits have one signature each, so Rust code can be generic over them:

```rust
fn label<T: RCoerceCharacter>(x: &T) -> Result<impl IntoR, RCoerceError> {
    x.as_character()
}
```

With a concrete type the return type is the one the impl names:
`RCoerceCharacter::as_character(&person)?` is a `String` above.

An impl without `#[miniextendr]` should repeat the trait's own return type,
`Result<impl IntoR, RCoerceError>`: rustc warns about a more specific one
(`refining_impl_trait`). `#[miniextendr]` turns that warning off for its impl.
