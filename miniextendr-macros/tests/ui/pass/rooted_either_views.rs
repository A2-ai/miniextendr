use miniextendr_api::{Either, ExternalPtr, Missing, RCow, StrVec, miniextendr};

#[miniextendr]
pub fn read(values: Either<RCow<'_, i32>, String>) -> usize {
    match values {
        Either::Left(values) => values.len(),
        Either::Right(text) => text.len(),
    }
}

#[derive(ExternalPtr)]
pub struct Reader;

#[miniextendr(env)]
impl Reader {
    pub fn new() -> Self { Self }
    pub fn left(&self, x: Either<i32, RCow<'_, i32>>) -> bool { x.is_left() }
}

#[miniextendr]
pub trait Inspect {
    fn nested(&self, values: Missing<Result<Either<StrVec<'_>, RCow<'_, i32>>, ()>>) -> bool {
        matches!(values, Missing::Present(Ok(Either::Left(_))))
    }
}

impl Inspect for Reader {}

#[miniextendr(env)]
impl Inspect for Reader {}

fn main() {}
