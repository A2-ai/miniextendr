use miniextendr_api::{ExternalPtr, miniextendr};

#[derive(ExternalPtr)]
pub struct Meter;

mod local {
    use super::*;

    #[miniextendr]
    pub trait Read { fn read(&self) -> i32; }

    #[miniextendr(env)]
    impl Read for Meter { fn read(&self) -> i32 { 3 } }
}

mod remote {
    use super::*;

    #[miniextendr]
    pub trait Read { fn read(&self) -> i32; }

    #[miniextendr(env)]
    impl Read for Meter { fn read(&self) -> i32 { 4 } }
}

fn main() {}
