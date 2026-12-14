//! Literal aliases are checked together at the offending spellings and targets.

use miniextendr_macros::miniextendr;

#[miniextendr]
fn bad(
    #[miniextendr(
        choices("red", "gray", "green"),
        aliases("" = "red", NA = "gray", red = "gray"),
        aliases(grey = "gray", grey = "gray", gr = "gray"),
        aliases(bleu = "blue")
    )]
    color: String,
) {
}

#[miniextendr]
fn no_choices(#[miniextendr(aliases(grey = "gray"))] color: String) {}

#[miniextendr(env)]
impl Palette {
    #[miniextendr(choices(color = "red, gray"), aliases(color(grey = "green")))]
    pub fn paint(&self, color: String) {}
}

fn main() {}
