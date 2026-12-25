//! A field of row-major data is indexed but has no flat native storage.
use super::{AltrepElement, AltrepSlice, SliceValues};
use crate::altrep::{RegisterAltrep, generic_altrep_class};
use crate::sys::altrep::R_altrep_class_t;
use crate::{Altrep, IntoRAltrep, NamedListBuilder, SEXP, TypedExternal};
use std::rc::Rc;

#[doc(hidden)]
pub struct RowField<Rows: ?Sized, Row, T> {
    rows: Rc<Rows>,
    select: fn(&Row) -> &T,
}

impl NamedListBuilder {
    /// Append a lazy column over a shared generation of rows. The selector
    /// must return a stable, immutable field. Neither the row nor the field
    /// has to implement `Clone`. Pass either `Rc<Vec<Row>>` or `Rc<[Row]>`
    /// with no reallocation. The slice and selected field must stay stable.
    ///
    /// Each column retains all the rows, even if extracted from the frame.
    /// Fixed-representation fields are not read during construction. An
    /// `Option<i32>` field is checked for `Some(i32::MIN)` up front so R
    /// can distinguish that number from a missing integer.
    ///
    /// ```no_run
    /// use miniextendr_api::NamedListBuilder;
    /// use std::rc::Rc;
    /// struct Row { id: i32, name: String }
    /// let rows = Rc::new(vec![Row { id: 1, name: "a".into() }]);
    /// let mut columns = NamedListBuilder::new();
    /// columns.push_field("id", &rows, |r| &r.id);
    /// columns.push_field("name", &rows, |r| &r.name);
    /// let df = columns.into_data_frame().unwrap();
    /// ```
    pub fn push_field<Rows, Row: 'static, T: 'static>(
        &mut self,
        name: impl Into<String>,
        rows: &Rc<Rows>,
        select: fn(&Row) -> &T,
    ) where
        Rows: AsRef<[Row]> + ?Sized + 'static,
        RowField<Rows, Row, T>: IntoRAltrep,
    {
        self.push(
            name,
            Altrep(RowField {
                rows: Rc::clone(rows),
                select,
            }),
        );
    }
}

impl<Rows: AsRef<[Row]> + ?Sized, Row, T> std::ops::Index<usize> for RowField<Rows, Row, T> {
    type Output = T;
    fn index(&self, i: usize) -> &T {
        (self.select)(&self.rows.as_ref().as_ref()[i])
    }
}

impl<Rows: AsRef<[Row]> + ?Sized + 'static, Row: 'static, T: AltrepElement> TypedExternal
    for RowField<Rows, Row, T>
{
    const TYPE_NAME: &'static str = "RowField";
    const TYPE_NAME_CSTR: &'static [u8] = b"RowField\0";
    const TYPE_ID_CSTR: &'static [u8] = b"miniextendr_api::RowField\0";
}

impl<Rows: AsRef<[Row]> + ?Sized + 'static, Row: 'static, T: AltrepElement> AltrepSlice
    for RowField<Rows, Row, T>
{
    type Element = T;
    const SNAPSHOT: bool = true;
    fn altrep_slice(&self) -> SliceValues<'_, T> {
        SliceValues::Rows(self.rows.as_ref().as_ref().len(), self)
    }
    fn source_slice(&self) -> Option<&[T]> {
        None
    }
    fn altrep_slice_mut(&mut self) -> Option<&mut [T]> {
        None
    }
}

impl<Rows: AsRef<[Row]> + ?Sized + 'static, Row: 'static, T: AltrepElement> RegisterAltrep
    for RowField<Rows, Row, T>
{
    fn get_or_init_class() -> R_altrep_class_t {
        generic_altrep_class::<Self>(|| std::any::type_name::<Self>().to_owned())
    }
    unsafe fn init_attributes(x: SEXP) {
        unsafe { super::set_slice_altrep_attributes::<Self>(x) };
    }
}

impl<Rows: AsRef<[Row]> + ?Sized + 'static, Row: 'static> IntoRAltrep
    for RowField<Rows, Row, Option<i32>>
{
    fn into_sexp_altrep(self) -> SEXP {
        super::optional::into_optional_altrep(self.rows.as_ref().as_ref().len(), self)
    }
}

// A unit enum need only implement UnitEnumFactor, not MatchArg or
// AltrepElement. Select a code by value without a second vector of codes.
struct FactorColumn<Rows: ?Sized, Row> {
    rows: Rc<Rows>,
    code: fn(&Row) -> i32,
}

impl<Rows: ?Sized + 'static, Row: 'static> TypedExternal for FactorColumn<Rows, Row> {
    const TYPE_NAME: &'static str = "FactorColumn";
    const TYPE_NAME_CSTR: &'static [u8] = b"FactorColumn\0";
    const TYPE_ID_CSTR: &'static [u8] = b"miniextendr_api::FactorColumn\0";
}

impl<Rows: AsRef<[Row]> + ?Sized, Row> super::AltrepLen for FactorColumn<Rows, Row> {
    fn altrep_len(&self) -> usize {
        self.rows.as_ref().as_ref().len()
    }
}

impl<Rows: AsRef<[Row]> + ?Sized, Row> super::AltIntegerData for FactorColumn<Rows, Row> {
    fn elt(&self, index: usize) -> i32 {
        (self.code)(&self.rows.as_ref().as_ref()[index])
    }
}

crate::impl_altinteger_from_data_generic!({Rows: ?Sized, Row} FactorColumn<Rows, Row> { Rows: AsRef<[Row]> + 'static, Row: 'static });

impl<Rows: AsRef<[Row]> + ?Sized + 'static, Row: 'static> RegisterAltrep
    for FactorColumn<Rows, Row>
{
    fn get_or_init_class() -> R_altrep_class_t {
        generic_altrep_class::<Self>(|| std::any::type_name::<Self>().to_owned())
    }
}

impl NamedListBuilder {
    /// Append the `#[dataframe(as_factor)]` column of a derived frame.
    #[doc(hidden)]
    pub fn push_factor_field<Rows: AsRef<[Row]> + ?Sized + 'static, Row: 'static>(
        &mut self,
        name: &str,
        rows: &Rc<Rows>,
        code: fn(&Row) -> i32,
        levels: &'static [&'static str],
    ) {
        use crate::{OwnedProtect, SexpExt};
        let source = FactorColumn {
            rows: Rc::clone(rows),
            code,
        };
        // SAFETY: protect the column before allocating its levels and class.
        unsafe {
            let x = OwnedProtect::new(source.into_sexp_altrep());
            let levels = OwnedProtect::new(crate::factor::build_levels_sexp(levels));
            x.get().set_levels(levels.get());
            x.get().set_class(crate::factor::factor_class_sexp());
            self.push_sexp(name, x.get());
        }
    }
}
