//! Test: async exports require the opt-in Tokio integration.

use miniextendr_macros::miniextendr;

#[miniextendr]
async fn bad_async() -> i32 {
    42
}

#[derive(miniextendr_api::ExternalPtr)]
struct Counter;

#[miniextendr(env)]
impl Counter {
    async fn get(&self) -> i32 { 42 }
}

fn main() {}
