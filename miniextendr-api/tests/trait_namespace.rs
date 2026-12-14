//! A trait namespace and an inherent method can bind the same R name (#1677).
use miniextendr_api::{ExternalPtr, miniextendr};

miniextendr_api::miniextendr_init!(trait_namespace);

#[miniextendr]
pub trait Measure {
    fn value(&self) -> i32;
}

#[derive(ExternalPtr)]
pub struct Reading(i32);

#[miniextendr(env, class = "Gauge")]
impl Reading {
    #[miniextendr(r_name = "Measure")]
    pub fn read(&self) -> i32 {
        self.0
    }
}

#[miniextendr(env)]
impl Measure for Reading {
    fn value(&self) -> i32 {
        self.read()
    }
}

#[derive(ExternalPtr)]
pub struct Meter;

#[miniextendr(r6)]
impl Meter {
    #[miniextendr(r_name = "Measure")]
    pub fn units() -> i32 {
        3
    }
}

#[miniextendr(r6)]
impl Measure for Meter {
    fn value(&self) -> i32 {
        4
    }
}

// An S3 trait with a static method writes Class$Trait even on an R6 class.
#[allow(non_camel_case_types)]
#[miniextendr]
pub trait new {
    fn limit() -> i32;
}

#[miniextendr(s3)]
impl new for Meter {
    fn limit() -> i32 {
        5
    }
}

#[derive(Default, ExternalPtr)]
pub struct Sample;

#[miniextendr(s3)]
impl Sample {
    pub fn new() -> Self {
        Self
    }
}

#[miniextendr(s3)]
impl new for Sample {
    fn limit() -> i32 {
        6
    }
}

#[test]
fn reports_every_namespace_that_would_replace_a_binding() {
    let result = std::panic::catch_unwind(miniextendr_api::registry::collect_r_wrappers);
    let error = result.expect_err("the writer accepted overlapping trait namespaces");
    let message = error.downcast_ref::<String>().expect("a writer diagnostic");
    for name in ["Gauge$Measure", "Meter$Measure", "Meter$new", "Sample$new"] {
        assert!(message.contains(name), "{message}");
    }
    assert!(message.contains("R6 generator"), "{message}");
    assert!(message.contains("constructor always binds"), "{message}");
    assert!(message.contains("r_name"), "{message}");
}
