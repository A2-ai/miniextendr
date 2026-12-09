//! Serializer for converting Rust values to R SEXP via serde.
//!
//! Implements `serde::Serializer` that produces R SEXPs, enabling `to_sexp(&value)`
//! to serialize any serde-compatible Rust type into R data structures.

use super::error::RSerdeError;
use crate::gc_protect::{OwnedProtect, ProtectScope};
use crate::into_r::IntoR;
use crate::sys::Rf_allocVector;
use crate::{SEXP, SEXPTYPE, SexpExt};
use serde::ser::{self, Serialize};

/// Serializer that converts Rust values directly to R SEXP.
///
/// # Type Mappings
///
/// | Rust Type | R Type |
/// |-----------|--------|
/// | `bool` | `logical(1)` |
/// | `i8/i16/i32` | `integer(1)` |
/// | `i64/u64/f32/f64` | `numeric(1)` |
/// | `String/&str` | `character(1)` |
/// | `Option<T>::None` | NA of appropriate type |
/// | `Vec<primitive>` | atomic vector |
/// | `Vec<struct>` | list of lists |
/// | `HashMap<String, T>` | named list |
/// | `struct` | named list |
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::serde::RSerializer;
/// use serde::Serialize;
///
/// #[derive(Serialize)]
/// struct Point { x: f64, y: f64 }
///
/// let p = Point { x: 1.0, y: 2.0 };
/// let sexp = RSerializer::to_sexp(&p).unwrap();
/// // Result: list(x = 1.0, y = 2.0)
/// ```
///
/// The field is private, so a value is serialized through
/// [`to_sexp`](Self::to_sexp): each container serializer holds a
/// [`ProtectScope`], and only serde's own nesting opens and ends them in the
/// LIFO order those scopes need.
pub struct RSerializer(());

impl RSerializer {
    /// Serialize a Rust value to an R SEXP.
    pub fn to_sexp<T: ?Sized + Serialize>(value: &T) -> Result<SEXP, RSerdeError> {
        value.serialize(RSerializer(()))
    }
}

impl ser::Serializer for RSerializer {
    type Ok = SEXP;
    type Error = RSerdeError;

    type SerializeSeq = SeqSerializer;
    type SerializeTuple = SeqSerializer;
    type SerializeTupleStruct = SeqSerializer;
    type SerializeTupleVariant = TupleVariantSerializer;
    type SerializeMap = MapSerializer;
    type SerializeStruct = StructSerializer;
    type SerializeStructVariant = StructVariantSerializer;

    fn serialize_bool(self, v: bool) -> Result<Self::Ok, Self::Error> {
        Ok(v.into_sexp())
    }

    fn serialize_i8(self, v: i8) -> Result<Self::Ok, Self::Error> {
        Ok(i32::from(v).into_sexp())
    }

    fn serialize_i16(self, v: i16) -> Result<Self::Ok, Self::Error> {
        Ok(i32::from(v).into_sexp())
    }

    fn serialize_i32(self, v: i32) -> Result<Self::Ok, Self::Error> {
        Ok(v.into_sexp())
    }

    fn serialize_i64(self, v: i64) -> Result<Self::Ok, Self::Error> {
        if let Ok(integer) = i32::try_from(v)
            && integer != i32::MIN
        {
            return self.serialize_i32(integer);
        }
        let double = v as f64;
        if double as i128 != i128::from(v) {
            return Err(RSerdeError::Overflow {
                from: "i64",
                to: "f64",
            });
        }
        self.serialize_f64(double)
    }

    fn serialize_u8(self, v: u8) -> Result<Self::Ok, Self::Error> {
        Ok(i32::from(v).into_sexp())
    }

    fn serialize_u16(self, v: u16) -> Result<Self::Ok, Self::Error> {
        Ok(i32::from(v).into_sexp())
    }

    fn serialize_u32(self, v: u32) -> Result<Self::Ok, Self::Error> {
        match i32::try_from(v) {
            Ok(integer) => self.serialize_i32(integer),
            Err(_) => self.serialize_f64(f64::from(v)),
        }
    }

    fn serialize_u64(self, v: u64) -> Result<Self::Ok, Self::Error> {
        if let Ok(integer) = i32::try_from(v) {
            return self.serialize_i32(integer);
        }
        let double = v as f64;
        if double as u128 != u128::from(v) {
            return Err(RSerdeError::Overflow {
                from: "u64",
                to: "f64",
            });
        }
        self.serialize_f64(double)
    }

    fn serialize_f32(self, v: f32) -> Result<Self::Ok, Self::Error> {
        Ok(f64::from(v).into_sexp())
    }

    fn serialize_f64(self, v: f64) -> Result<Self::Ok, Self::Error> {
        Ok(v.into_sexp())
    }

    fn serialize_char(self, v: char) -> Result<Self::Ok, Self::Error> {
        let mut buf = [0u8; 4];
        let s = v.encode_utf8(&mut buf);
        self.serialize_str(s)
    }

    fn serialize_str(self, v: &str) -> Result<Self::Ok, Self::Error> {
        Ok(v.into_sexp())
    }

    fn serialize_bytes(self, v: &[u8]) -> Result<Self::Ok, Self::Error> {
        Ok(v.into_sexp())
    }

    fn serialize_none(self) -> Result<Self::Ok, Self::Error> {
        // None becomes R NULL
        // For NA handling, use Option<T> which maps None -> NA in specific contexts
        Ok(SEXP::nil())
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<Self::Ok, Self::Error> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<Self::Ok, Self::Error> {
        Ok(SEXP::nil())
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<Self::Ok, Self::Error> {
        Ok(SEXP::nil())
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<Self::Ok, Self::Error> {
        // Unit variant becomes a character scalar: "VariantName"
        self.serialize_str(variant)
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        name: &'static str,
        value: &T,
    ) -> Result<Self::Ok, Self::Error> {
        // An `RObject` is its object.
        if name == super::robject::MARKER {
            return super::robject::written().ok_or_else(|| {
                ser::Error::custom("the `serde::RObject` marker without an `RObject`")
            });
        }
        // A field under `as_character` & co. (#2164) becomes one vector of
        // that type; any other newtype struct is transparent.
        match super::rvalue_ser::Atomic::from_marker(name) {
            Some(atomic) => Ok(atomic.coerce(super::to_rvalue(value)?)?.into_sexp()),
            None => value.serialize(self),
        }
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Self::Ok, Self::Error> {
        // Newtype variant: list(VariantName = value)
        let inner = value.serialize(RSerializer(()))?;
        Ok(make_tagged_list(variant, inner))
    }

    fn serialize_seq(self, len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        Ok(SeqSerializer::new(len))
    }

    fn serialize_tuple(self, len: usize) -> Result<Self::SerializeTuple, Self::Error> {
        Ok(SeqSerializer::new(Some(len)))
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        Ok(SeqSerializer::new(Some(len)))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        Ok(TupleVariantSerializer {
            variant,
            inner: SeqSerializer::new(Some(len)),
        })
    }

    fn serialize_map(self, len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        Ok(MapSerializer::new(len))
    }

    fn serialize_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        Ok(StructSerializer::new(len))
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        Ok(StructVariantSerializer {
            variant,
            inner: StructSerializer::new(len),
        })
    }
}

/// Serializer for sequences (Vec, tuples).
///
/// Uses smart dispatch: if all elements are homogeneous scalars of the same
/// primitive type, coalesces into an R atomic vector. Otherwise creates a list.
pub struct SeqSerializer {
    elements: Vec<SEXP>,
    /// Track element type for potential coalescing.
    element_type: Option<SEXPTYPE>,
    /// Track whether all elements are scalar.
    all_scalar: bool,
    /// An element is an `RObject`, which stays an element of a list.
    has_object: bool,
    /// Keeps element SEXPs protected until `.end()` assembles the container;
    /// drop balances the protect stack even on early-`Err` paths.
    scope: ProtectScope,
}

impl SeqSerializer {
    fn new(len: Option<usize>) -> Self {
        SeqSerializer {
            elements: Vec::with_capacity(len.unwrap_or(0)),
            element_type: None,
            all_scalar: true,
            has_object: false,
            // SAFETY: serializers run on the R main thread — every method
            // allocates through the R API.
            scope: unsafe { ProtectScope::new() },
        }
    }
}

impl ser::SerializeSeq for SeqSerializer {
    type Ok = SEXP;
    type Error = RSerdeError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        super::robject::forget_written();
        let elem = value.serialize(RSerializer(()))?;
        self.has_object |= super::robject::is_written(elem);

        // Track homogeneity for smart dispatch
        let elem_len = elem.xlength();
        let elem_type = elem.type_of();

        if elem_len != 1 {
            self.all_scalar = false;
        }

        match self.element_type {
            None => self.element_type = Some(elem_type),
            Some(t) if t != elem_type => self.all_scalar = false,
            _ => {}
        }

        // Protect intermediate SEXP from GC during subsequent serializations;
        // the scope unprotects when `self` drops after `.end()`.
        let elem = unsafe { self.scope.protect_raw(elem) };
        self.elements.push(elem);
        Ok(())
    }

    fn end(self) -> Result<Self::Ok, Self::Error> {
        if self.has_object {
            return Ok(crate::list::List::from_raw_values(self.elements).as_sexp());
        }
        Ok(crate::list::List::from_scalars_or_list(&self.elements).as_sexp())
    }
}

impl ser::SerializeTuple for SeqSerializer {
    type Ok = SEXP;
    type Error = RSerdeError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        ser::SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<Self::Ok, Self::Error> {
        // Tuples always become lists (heterogeneous by nature)
        Ok(create_r_list(&self.elements))
    }
}

impl ser::SerializeTupleStruct for SeqSerializer {
    type Ok = SEXP;
    type Error = RSerdeError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        ser::SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<Self::Ok, Self::Error> {
        Ok(create_r_list(&self.elements))
    }
}

/// Serializer for tuple variants: `Enum::Variant(a, b)` -> `list(Variant = list(a, b))`
pub struct TupleVariantSerializer {
    variant: &'static str,
    inner: SeqSerializer,
}

impl ser::SerializeTupleVariant for TupleVariantSerializer {
    type Ok = SEXP;
    type Error = RSerdeError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        ser::SerializeSeq::serialize_element(&mut self.inner, value)
    }

    fn end(self) -> Result<Self::Ok, Self::Error> {
        // `inner_list` arrives unprotected; `make_tagged_list` roots it before
        // allocating the wrapper list. `self.inner.scope` drops with `self`.
        let inner_list = create_r_list(&self.inner.elements);
        Ok(make_tagged_list(self.variant, inner_list))
    }
}

/// Serializer for maps (HashMap, BTreeMap).
pub struct MapSerializer {
    keys: Vec<String>,
    values: Vec<SEXP>,
    /// Keeps value SEXPs protected until `.end()` assembles the named list.
    scope: ProtectScope,
}

impl MapSerializer {
    fn new(len: Option<usize>) -> Self {
        let cap = len.unwrap_or(0);
        MapSerializer {
            keys: Vec::with_capacity(cap),
            values: Vec::with_capacity(cap),
            // SAFETY: serializers run on the R main thread — every method
            // allocates through the R API.
            scope: unsafe { ProtectScope::new() },
        }
    }
}

impl ser::SerializeMap for MapSerializer {
    type Ok = SEXP;
    type Error = RSerdeError;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), Self::Error> {
        // Keys must be strings for R named lists
        let key_sexp = key.serialize(RSerializer(()))?;
        let key_str = sexp_to_string(key_sexp)?;
        self.keys.push(key_str);
        Ok(())
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        let val = value.serialize(RSerializer(()))?;
        let val = unsafe { self.scope.protect_raw(val) };
        self.values.push(val);
        Ok(())
    }

    fn end(self) -> Result<Self::Ok, Self::Error> {
        Ok(create_named_list(&self.keys, &self.values))
    }
}

/// Serializer for structs.
pub struct StructSerializer {
    fields: Vec<(&'static str, SEXP)>,
    /// Keeps field SEXPs protected until `.end()` assembles the named list.
    scope: ProtectScope,
}

impl StructSerializer {
    fn new(len: usize) -> Self {
        StructSerializer {
            fields: Vec::with_capacity(len),
            // SAFETY: serializers run on the R main thread — every method
            // allocates through the R API.
            scope: unsafe { ProtectScope::new() },
        }
    }
}

impl ser::SerializeStruct for StructSerializer {
    type Ok = SEXP;
    type Error = RSerdeError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        let val = value.serialize(RSerializer(()))?;
        let val = unsafe { self.scope.protect_raw(val) };
        self.fields.push((key, val));
        Ok(())
    }

    fn end(self) -> Result<Self::Ok, Self::Error> {
        let names: Vec<&str> = self.fields.iter().map(|(k, _)| *k).collect();
        let values: Vec<SEXP> = self.fields.iter().map(|(_, v)| *v).collect();
        Ok(create_named_list_static(&names, &values))
    }
}

/// Serializer for struct variants: `Enum::Variant { a, b }` -> `list(Variant = list(a=..., b=...))`
pub struct StructVariantSerializer {
    variant: &'static str,
    inner: StructSerializer,
}

impl ser::SerializeStructVariant for StructVariantSerializer {
    type Ok = SEXP;
    type Error = RSerdeError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        ser::SerializeStruct::serialize_field(&mut self.inner, key, value)
    }

    fn end(self) -> Result<Self::Ok, Self::Error> {
        // `inner` arrives unprotected (the struct's scope dropped inside
        // `SerializeStruct::end`); `make_tagged_list` protects it before
        // allocating the wrapper list.
        let inner = ser::SerializeStruct::end(self.inner)?;
        Ok(make_tagged_list(self.variant, inner))
    }
}

// region: Helper functions

/// Create an unnamed R list from SEXPs.
fn create_r_list(elements: &[SEXP]) -> SEXP {
    let n: isize = elements
        .len()
        .try_into()
        .expect("list length exceeds isize::MAX");
    let sexp = unsafe { OwnedProtect::new(Rf_allocVector(SEXPTYPE::VECSXP, n)) };

    for (i, &elem) in elements.iter().enumerate() {
        let idx: isize = i.try_into().expect("index exceeds isize::MAX");
        sexp.get().set_vector_elt(idx, elem);
    }

    sexp.get()
}

/// Create a named R list from string keys and SEXP values.
fn create_named_list(keys: &[String], values: &[SEXP]) -> SEXP {
    debug_assert_eq!(keys.len(), values.len());
    let n: isize = keys
        .len()
        .try_into()
        .expect("list length exceeds isize::MAX");

    let list = unsafe { OwnedProtect::new(Rf_allocVector(SEXPTYPE::VECSXP, n)) };
    let names = unsafe { OwnedProtect::new(Rf_allocVector(SEXPTYPE::STRSXP, n)) };

    for (i, (key, &value)) in keys.iter().zip(values.iter()).enumerate() {
        let idx: isize = i.try_into().expect("index exceeds isize::MAX");
        list.get().set_vector_elt(idx, value);
        names.get().set_string_elt(idx, SEXP::charsxp(key));
    }

    list.get().set_names(names.get());
    list.get()
}

/// Create a named R list from static string keys and SEXP values.
fn create_named_list_static(keys: &[&str], values: &[SEXP]) -> SEXP {
    debug_assert_eq!(keys.len(), values.len());
    let n: isize = keys
        .len()
        .try_into()
        .expect("list length exceeds isize::MAX");

    let list = unsafe { OwnedProtect::new(Rf_allocVector(SEXPTYPE::VECSXP, n)) };
    let names = unsafe { OwnedProtect::new(Rf_allocVector(SEXPTYPE::STRSXP, n)) };

    for (i, (&key, &value)) in keys.iter().zip(values.iter()).enumerate() {
        let idx: isize = i.try_into().expect("index exceeds isize::MAX");
        list.get().set_vector_elt(idx, value);
        names.get().set_string_elt(idx, SEXP::charsxp(key));
    }

    list.get().set_names(names.get());
    list.get()
}

/// Create a tagged list: `list(tag = value)`
///
/// `value` may arrive unprotected (callers pass freshly assembled containers),
/// so it is rooted here before the wrapper allocations can trigger GC.
fn make_tagged_list(tag: &str, value: SEXP) -> SEXP {
    let scope = unsafe { ProtectScope::new() };
    let value = unsafe { scope.protect_raw(value) };
    let list = unsafe { OwnedProtect::new(Rf_allocVector(SEXPTYPE::VECSXP, 1)) };
    let names = unsafe { OwnedProtect::new(Rf_allocVector(SEXPTYPE::STRSXP, 1)) };

    list.get().set_vector_elt(0, value);
    names.get().set_string_elt(0, SEXP::charsxp(tag));
    list.get().set_names(names.get());

    list.get()
}

/// Extract a string from a SEXP (must be STRSXP of length 1).
fn sexp_to_string(sexp: SEXP) -> Result<String, RSerdeError> {
    let charsxp = crate::from_r::scalar_charsxp(sexp).map_err(|_| RSerdeError::NonStringKey)?;
    if charsxp == SEXP::na_string() {
        return Err(RSerdeError::NonStringKey);
    }

    let s = unsafe { crate::from_r::try_charsxp_to_str(charsxp) }.map_err(RSerdeError::not_text)?;
    Ok(s.to_string())
}
// endregion
