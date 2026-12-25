//! Test: `TryFromList` fills an `#[list(skip)]` or `#[list(skip_read)]` field
//! with `Default::default()`, so the field's type must be `Default`; the error
//! points at the field's type.

use miniextendr_api::TryFromList;

struct Opaque(std::rc::Rc<i32>);
struct Unread(std::rc::Rc<i32>);

#[derive(TryFromList)]
struct In {
    a: i32,
    #[list(skip)]
    skipped: Opaque,
    #[list(skip_read)]
    unread: Unread,
}

fn main() {}
