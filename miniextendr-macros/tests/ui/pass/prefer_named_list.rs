//! Only the R wrapper collects pairs. Rust sees the original owner or borrow.
use miniextendr_api::{ExternalPtr, miniextendr};

type Pairs = Vec<(String, i32)>;

#[miniextendr(prefer = "named_list")]
pub fn pairs() -> Pairs {
    vec![("a".into(), 1), ("a".into(), 2)]
}

#[miniextendr(prefer = "named_list")]
pub fn borrowed() -> &'static [(&'static str, i32)] {
    &[("b", 3)]
}

#[derive(ExternalPtr)]
pub struct Sample;

#[miniextendr(env)]
impl Sample {
    pub fn new() -> Self { Self }

    #[miniextendr(prefer = "named_list")]
    pub fn optional(&self) -> Option<Pairs> { Some(pairs()) }

    #[miniextendr(prefer = "named_list")]
    pub fn fallible(&self) -> Result<Pairs, String> { Ok(pairs()) }
}

#[miniextendr(prefer = "named_vector")]
pub fn scores() -> Result<Pairs, String> { Ok(pairs()) }

fn main() {
    let x = Sample::new();
    assert_eq!(scores().unwrap(), pairs());
    let values: Pairs = x.optional().unwrap();
    assert_eq!(values, x.fallible().unwrap());
    assert_eq!(borrowed()[0].1, 3);
}
