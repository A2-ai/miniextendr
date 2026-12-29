//! Distinct Rust paths whose original generated identifiers coincided (#1677).
#![allow(non_snake_case, non_camel_case_types)]

use miniextendr_api::externalptr::RSidecar;
use miniextendr_api::r_coerce::{RCoerceCharacter, RCoerceError};
use miniextendr_api::wasm_registry_writer::{CallDefRow, format_wasm_registry};
use miniextendr_api::{ExternalPtr, MatchArg, SEXP, miniextendr, registry};

miniextendr_api::miniextendr_init!(symbol_joins);

// A_b shared a registration static with A::b, A__b its C symbol.
#[miniextendr]
pub fn A_b() -> i32 {
    1
}

#[miniextendr]
pub fn A__b() -> i32 {
    2
}

#[derive(ExternalPtr)]
pub struct A(i32);

#[miniextendr(env)]
impl A {
    pub fn new(value: i32) -> Self {
        Self(value)
    }

    pub fn b(&self) -> i32 {
        self.0
    }

    #[miniextendr(r_name = "leading")]
    pub fn _b(&self) -> i32 {
        self.0 + 1
    }

    pub fn Read__b(&self) -> i32 {
        self.0 + 2
    }
}

#[miniextendr(env)]
impl A {
    // Inferred in this block, then demoted to a static by the other block's new.
    pub fn from_value(value: i32) -> Self {
        Self(value)
    }
}

#[test]
fn each_impl_registers_its_methods_once_even_with_a_constructor_fallback() {
    let blocks: Vec<_> = registry::MX_CLASS_BLOCKS
        .iter()
        .filter(|block| block.class.rust_type == "A")
        .collect();
    assert_eq!(blocks.len(), 2);
    let constructor = blocks.iter().find(|block| block.demoted.is_some()).unwrap();
    assert_eq!(constructor.calls.len(), 1);
    let calls = registry::call_defs();
    let methods: Vec<_> = blocks.iter().flat_map(|block| block.calls).collect();
    assert_eq!(methods.len(), 5);
    for method in methods {
        // SAFETY: the macro emits static C string literals for every name.
        let name = unsafe { std::ffi::CStr::from_ptr(method.name) };
        let count = calls
            .iter()
            .filter(|row| {
                // SAFETY: the collector omits the null sentinel.
                unsafe { std::ffi::CStr::from_ptr(row.name) == name }
            })
            .count();
        assert_eq!(count, 1, "{name:?}");
    }
}

#[derive(ExternalPtr)]
pub struct A_(i32);

#[miniextendr(env)]
impl A_ {
    pub fn b(&self) -> i32 {
        self.0 + 3
    }
}

#[miniextendr]
pub trait Read {
    const LIMIT: i32;
    fn b(&self) -> i32;
}

#[miniextendr(env)]
impl Read for A {
    const LIMIT: i32 = 42;

    fn b(&self) -> i32 {
        self.0 + 4
    }
}

#[miniextendr]
impl RCoerceCharacter for A {
    fn as_character(&self) -> Result<String, RCoerceError> {
        Ok(self.0.to_string())
    }
}

#[test]
fn trait_routines_belong_to_their_impl_and_register_once() {
    let mut groups = Vec::new();
    let calls = registry::call_defs();
    for entry in registry::MX_TRAIT_IMPLS
        .iter()
        .filter(|entry| (entry.type_path)() == std::any::type_name::<A>())
    {
        let mut arities = Vec::new();
        for routine in entry.calls {
            arities.push(routine.numArgs);
            // SAFETY: both collections contain static C names, no sentinels.
            let matches = |row: &&miniextendr_api::sys::R_CallMethodDef| unsafe {
                std::ffi::CStr::from_ptr(row.name) == std::ffi::CStr::from_ptr(routine.name)
            };
            assert_eq!(calls.iter().filter(matches).count(), 1);
        }
        arities.sort_unstable();
        groups.push((entry.trait_name, arities));
    }
    groups.sort_unstable();
    assert_eq!(
        groups,
        [("RCoerceCharacter", vec![2]), ("Read", vec![1, 2])]
    );
}

// The two fields used to share both C symbols and all three private statics.
#[derive(ExternalPtr)]
#[externalptr(s7)]
pub struct Node {
    #[r_data]
    _r: RSidecar,
    #[r_data]
    pub sub_id: i32,
}

#[derive(ExternalPtr)]
#[externalptr(s7)]
pub struct Node_sub {
    #[r_data]
    _r: RSidecar,
    #[r_data]
    pub id: i32,
}

#[test]
fn sidecar_readers_and_setters_belong_to_their_own_type() {
    for (owner, suffix) in [("Node", "Node_sub_id"), ("Node_sub", "0_8_Node_sub_2_id")] {
        let entry = registry::MX_SIDECAR_ACCESSORS
            .iter()
            .find(|entry| entry.rust_type == owner)
            .unwrap();
        for (calls, op, arity) in [(entry.readers, "get", 2), (entry.setters, "set", 3)] {
            assert_eq!(calls.len(), 1);
            let call = &calls[0];
            // SAFETY: the generated entry holds a static C string literal.
            let name = unsafe { std::ffi::CStr::from_ptr(call.name) };
            assert_eq!(
                name.to_bytes(),
                format!("C_symbol_joins__mx_rdata_{op}_{suffix}").as_bytes()
            );
            assert_eq!(call.numArgs, arity);
        }
    }
}

#[miniextendr(c_symbol = "chosen__symbol")]
pub fn custom() -> i32 {
    5
}

#[derive(Copy, Clone, MatchArg)]
pub enum Line {
    Solid,
    Dashed,
}

#[derive(Copy, Clone, MatchArg)]
pub enum Shape {
    Dot,
    Cross,
}

// The choice lists of `plot(type_kind)` and `plot_type(kind)` shared a
// placeholder, and that of `a` started the one of `a__b`.
#[miniextendr]
pub fn plot(#[miniextendr(match_arg)] type_kind: Line) -> i32 {
    type_kind as i32
}

#[miniextendr]
pub fn plot_type(#[miniextendr(match_arg)] kind: Shape) -> i32 {
    kind as i32
}

#[miniextendr]
pub fn both(#[miniextendr(match_arg)] a: Line, #[miniextendr(match_arg)] a__b: Shape) -> i32 {
    a as i32 + a__b as i32
}

// The writer read the class reference of `Grid_` as `Grid`'s.
#[derive(ExternalPtr)]
pub struct Grid(i32);

#[miniextendr(s3, class = "Lattice")]
impl Grid {
    pub fn cells(&self) -> i32 {
        self.0
    }
}

#[derive(ExternalPtr)]
pub struct Grid_(i32);

#[miniextendr(s3, class = "Mesh")]
impl Grid_ {
    pub fn cells(&self) -> i32 {
        self.0
    }
}

#[miniextendr]
pub trait Area {
    fn area(&self) -> i32;
}

#[miniextendr(s3)]
impl Area for Grid {
    fn area(&self) -> i32 {
        self.0
    }
}

#[miniextendr(s3)]
impl Area for Grid_ {
    fn area(&self) -> i32 {
        self.0
    }
}

/// # Safety
/// The caller supplies an R object valid for the duration of the call.
#[miniextendr]
#[unsafe(no_mangle)]
pub unsafe extern "C-unwind" fn raw__identity(value: SEXP) -> SEXP {
    value
}

#[test]
fn r_wrappers_and_wasm_use_the_distinct_native_symbols() {
    let calls: Vec<_> = registry::call_defs()
        .iter()
        .map(|entry| CallDefRow {
            // SAFETY: the macro registers a static C string for each routine.
            name: unsafe { std::ffi::CStr::from_ptr(entry.name) }
                .to_str()
                .unwrap()
                .to_owned(),
            num_args: entry.numArgs,
        })
        .collect();
    let wasm = format_wasm_registry(&calls, &[], &[], &[], &[]);
    let r = registry::collect_r_wrappers().join("\n");
    // The R wrappers of `A_b` and `A__b` pass their frame to a frame entry,
    // which calls the C wrapper: both routines are registered, and R names
    // only the frame entry.
    let behind_a_frame_entry = ["C_symbol_joins_A_b", "C_symbol_joins_0_4_A__b"];
    for symbol in [
        "C_symbol_joins_A_b",
        "C_symbol_joins_0_4_A__b",
        "C_symbol_joins__mx_frame_A_b",
        "C_symbol_joins__mx_frame_0_4_A__b",
        "C_symbol_joins_A__b",
        "C_symbol_joins_A___b",
        "C_symbol_joins_0_2_A__1_b",
        "C_symbol_joins_A__Read__b",
        "C_symbol_joins_A__Read__LIMIT",
        "C_symbol_joins_A__RCoerceCharacter__as_character",
        "C_symbol_joins_0_1_A_7_Read__b",
        "C_symbol_joins__mx_rdata_get_Node_sub_id",
        "C_symbol_joins__mx_rdata_set_Node_sub_id",
        "C_symbol_joins__mx_rdata_get_0_8_Node_sub_2_id",
        "C_symbol_joins__mx_rdata_set_0_8_Node_sub_2_id",
        "chosen__symbol",
        "raw__identity",
    ] {
        assert_eq!(
            r.contains(&format!(".Call({symbol},")),
            !behind_a_frame_entry.contains(&symbol),
            "{symbol} in the R wrappers"
        );
        assert_eq!(
            wasm.matches(&format!("pub fn {symbol}(")).count(),
            1,
            "{symbol}"
        );
        assert!(
            wasm.contains(&format!("name: c\"{symbol}\".as_ptr()")),
            "{symbol}"
        );
    }
}

#[test]
fn written_choices_and_class_names_follow_their_own_item() {
    let path = std::env::temp_dir().join(format!("symbol-joins-{}.R", std::process::id()));
    registry::write_r_wrappers_to_file(path.to_str().unwrap(), None);
    let r = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    for line in [
        r#"plot <- function(type_kind = c("Solid", "Dashed")) {"#,
        r#"plot_type <- function(kind = c("Dot", "Cross")) {"#,
        r#"both <- function(a = c("Solid", "Dashed"), a__b = c("Dot", "Cross")) {"#,
        r#"#' @param type_kind One of "Solid", "Dashed"."#,
        r#"#' @param kind One of "Dot", "Cross"."#,
        "area.Lattice <- function(x, ...) {",
        "area.Mesh <- function(x, ...) {",
    ] {
        assert!(r.lines().any(|l| l == line), "no `{line}` in:\n{r}");
    }
    assert!(!r.contains(".__MX_"), "unresolved placeholder in:\n{r}");
}
