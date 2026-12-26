use miniextendr_api::miniextendr;

#[miniextendr(prefer = "lazy")]
fn scalar() -> i32 {
    42
}

#[miniextendr(prefer = "lazy")]
fn unit() {}

#[miniextendr(serialize, prefer = "lazy")]
fn two_writers() -> Vec<i32> {
    vec![1]
}

#[miniextendr(prefer = "lazy", prefer = "auto")]
fn duplicate() -> Vec<i32> {
    vec![1]
}

#[miniextendr(prefer = "list")]
fn two_conversions() -> miniextendr_api::Lazy<Vec<i32>> {
    miniextendr_api::Lazy(vec![1])
}

#[derive(miniextendr_api::ExternalPtr)]
struct Counter;

#[miniextendr(env)]
impl Counter {
    #[miniextendr(prefer = "lazy")]
    pub fn new() -> Self {
        Self
    }
}

fn main() {}
