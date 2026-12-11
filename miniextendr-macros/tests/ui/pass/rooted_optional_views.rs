//! Reported parameter shapes must work through the generated wrappers and trait View.
use miniextendr_api::{ExternalPtr, Missing, RCow, StrVec, miniextendr};

#[miniextendr]
pub fn read(strings: Missing<StrVec<'_>>, values: Result<RCow<'_, i32>, ()>) -> usize {
    usize::from(matches!(strings, Missing::Present(_))) + values.map_or(0, |v| v.len())
}

#[derive(ExternalPtr)]
pub struct Reader;

#[miniextendr(env)]
impl Reader {
    pub fn new() -> Self { Self }
    pub fn optional(&self, strings: Missing<StrVec<'_>>) -> bool {
        matches!(strings, Missing::Present(_))
    }
}

#[miniextendr]
pub trait ReadViews {
    fn read_views(&self, strings: Missing<StrVec<'_>>, values: Result<RCow<'_, i32>, ()>) -> usize;
    fn nested(&self, strings: Missing<Result<StrVec<'_>, ()>>) -> bool {
        matches!(strings, Missing::Present(Ok(_)))
    }
}

#[miniextendr(env)]
impl ReadViews for Reader {
    fn read_views(&self, strings: Missing<StrVec<'_>>, values: Result<RCow<'_, i32>, ()>) -> usize {
        read(strings, values)
    }
}

fn main() {}
