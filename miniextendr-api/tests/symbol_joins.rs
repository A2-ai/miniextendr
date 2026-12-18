//! Distinct Rust paths whose original generated identifiers coincided (#1677).
#![allow(non_snake_case, non_camel_case_types)]

use miniextendr_api::externalptr::RSidecar;
use miniextendr_api::wasm_registry_writer::{CallDefRow, format_wasm_registry};
use miniextendr_api::{ExternalPtr, SEXP, miniextendr, registry};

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
    fn b(&self) -> i32;
}

#[miniextendr(env)]
impl Read for A {
    fn b(&self) -> i32 {
        self.0 + 4
    }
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

#[miniextendr(c_symbol = "chosen__symbol")]
pub fn custom() -> i32 {
    5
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
