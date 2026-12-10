use miniextendr_api::{ExternalPtr, miniextendr};

#[miniextendr]
pub trait Counter {
    fn count(&self) -> i32;
}

mod first {
    use super::*;

    #[derive(ExternalPtr)]
    pub struct Gauge;

    #[miniextendr(env)]
    impl Counter for Gauge {
        fn count(&self) -> i32 { 1 }
    }
}

mod second {
    use super::*;

    #[derive(ExternalPtr)]
    pub struct Gauge;

    #[miniextendr(env)]
    impl Counter for Gauge {
        fn count(&self) -> i32 { 2 }
    }
}

fn main() {}
