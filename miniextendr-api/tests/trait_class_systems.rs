//! The class and its trait implementations can live in different source files.
use miniextendr_api::{ExternalPtr, miniextendr};

miniextendr_api::miniextendr_init!(trait_class_systems);

#[derive(Default, ExternalPtr)]
pub struct Record;

#[miniextendr(r6)]
impl Record {
    pub fn new() -> Self {
        Self
    }
}

#[miniextendr]
pub trait Probe {
    fn value(&self) -> i32;
}

#[miniextendr]
pub trait DefaultProbe {
    fn inherited(&self) -> i32 {
        42
    }
}

impl<T: Probe> DefaultProbe for T {}

#[path = "trait_class_systems/implementations.rs"]
mod implementations;

#[test]
fn rejects_both_written_and_empty_trait_impls_across_files() {
    let result = std::panic::catch_unwind(miniextendr_api::registry::collect_r_wrappers);
    let error = result.expect_err("the writer accepted trait wrappers for another class system");
    let message = error.downcast_ref::<String>().expect("a writer diagnostic");
    for name in ["Probe", "DefaultProbe", "r6", "s4", "s7"] {
        assert!(message.contains(name), "{message}");
    }
    assert_eq!(
        message.matches("implementations.rs:").count(),
        2,
        "{message}"
    );
    assert_eq!(
        message.matches("trait_class_systems.rs:").count(),
        2,
        "{message}"
    );
}
