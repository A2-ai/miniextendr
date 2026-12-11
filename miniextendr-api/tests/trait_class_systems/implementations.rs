use super::Record;
use miniextendr_api::miniextendr;

#[miniextendr(s7)]
impl super::Probe for Record {
    fn value(&self) -> i32 {
        7
    }
}

#[miniextendr(s4)]
impl super::DefaultProbe for Record {}
