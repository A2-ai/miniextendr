//! Standard collections as ALTREP returns and as derived struct fields.

use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet, LinkedList};

use miniextendr_api::condition::RError;
use miniextendr_api::{Altrep, AltrepReal, IntoR, Lazy, NamedVector, RFactor, SEXP, miniextendr};

/// The one element type of these fixtures that is a factor in R.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, RFactor)]
pub enum Suit {
    Clubs,
    Hearts,
    Spades,
}

// region: Collections moved into R

#[miniextendr(noexport)]
pub fn altrep_heap(values: Vec<i32>) -> Lazy<BinaryHeap<i32>> {
    Lazy::new(BinaryHeap::from(values))
}

/// The same heap, copied to R in its backing order.
#[miniextendr(noexport)]
pub fn eager_heap(values: Vec<i32>) -> BinaryHeap<i32> {
    BinaryHeap::from(values)
}

#[miniextendr(noexport)]
pub fn altrep_linked_list(values: Vec<Option<String>>) -> Lazy<LinkedList<Option<String>>> {
    Lazy::new(values.into_iter().collect())
}

#[miniextendr(noexport)]
pub fn altrep_tree_set(values: Vec<Suit>) -> Lazy<BTreeSet<Suit>> {
    Lazy::new(values.into_iter().collect())
}

#[miniextendr(noexport)]
pub fn altrep_hash_set(values: Vec<String>) -> Lazy<HashSet<String>> {
    Lazy::new(values.into_iter().collect())
}

/// `names` and, for each, the integers up to its position.
fn groups(names: Vec<String>) -> impl Iterator<Item = (String, Vec<i32>)> {
    names
        .into_iter()
        .zip(1..)
        .map(|(name, i)| (name, (1..=i).collect()))
}

#[miniextendr(noexport)]
pub fn altrep_tree_list(names: Vec<String>) -> Lazy<BTreeMap<String, Vec<i32>>> {
    Lazy::new(groups(names).collect())
}

#[miniextendr(noexport)]
pub fn eager_tree_list(names: Vec<String>) -> BTreeMap<String, Vec<i32>> {
    groups(names).collect()
}

#[miniextendr(noexport)]
pub fn altrep_hash_list(names: Vec<String>) -> Lazy<HashMap<String, Vec<i32>>> {
    Lazy::new(groups(names).collect())
}

/// `n` children; every tenth is `NULL`.
#[miniextendr(noexport)]
pub fn altrep_large_list(n: i32) -> Lazy<BTreeMap<String, Option<Vec<i32>>>> {
    Lazy::new(
        (1..=n)
            .map(|i| (format!("n{i:06}"), (i % 10 != 0).then(|| vec![i, -i])))
            .collect(),
    )
}

fn counts(n: i32) -> NamedVector<BTreeMap<String, i32>> {
    NamedVector((1..=n).map(|i| (format!("name-{i:09}"), i)).collect())
}

#[miniextendr(noexport)]
pub fn altrep_named_counts(n: i32) -> Lazy<NamedVector<BTreeMap<String, i32>>> {
    Lazy::new(counts(n))
}

#[miniextendr(noexport)]
pub fn eager_named_counts(n: i32) -> NamedVector<BTreeMap<String, i32>> {
    counts(n)
}

/// Converts to the integer, or fails for a negative one.
pub struct Checked(i32);

impl IntoR for Checked {
    type Error = RError;
    const OUTLIVES_CALL: bool = true;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        if self.0 < 0 {
            return Err(RError::new("the value is negative").class("miniextendr_error_negative"));
        }
        Ok(self.0.into_sexp())
    }
}

#[miniextendr(noexport)]
pub fn altrep_checked_list(values: Vec<i32>) -> Lazy<BTreeMap<String, Checked>> {
    let named = |(i, value)| (format!("v{i}"), Checked(value));
    Lazy::new((1..).zip(values).map(named).collect())
}

/// Reads an R list that only the current call keeps alive.
pub enum FromCall {
    /// The object itself.
    Same(SEXP),
    /// A new list with the same children.
    Copy(SEXP),
}

impl IntoR for FromCall {
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(match self {
            Self::Same(x) => x,
            Self::Copy(x) => unsafe { miniextendr_api::sys::Rf_shallow_duplicate(x) },
        })
    }
}

/// A map whose values depend on the argument `x`: they convert during the call.
#[miniextendr(noexport)]
pub fn altrep_borrowed_list(x: SEXP) -> Lazy<BTreeMap<String, FromCall>> {
    Lazy::new(BTreeMap::from([
        ("copy".to_string(), FromCall::Copy(x)),
        ("x".to_string(), FromCall::Same(x)),
    ]))
}

// endregion

// region: Collections in a derived struct

/// A named double vector over a map field, read next to another field.
#[derive(AltrepReal)]
#[altrep(field = "prices")]
pub struct Prices {
    currency: String,
    prices: BTreeMap<String, f64>,
}

#[miniextendr(noexport)]
pub fn altrep_prices(names: Vec<String>, prices: Vec<f64>) -> Prices {
    Prices {
        currency: "EUR".to_string(),
        prices: names.into_iter().zip(prices).collect(),
    }
}

/// What Rust still holds, whatever R wrote to its copy.
#[miniextendr(noexport)]
pub fn altrep_prices_source(prices: PricesRef) -> String {
    let prices = prices.borrow();
    let total: f64 = prices.prices.values().sum();
    format!("{total} {}", prices.currency)
}

/// A factor over a set field.
#[derive(Altrep)]
pub struct Suits(BTreeSet<Suit>);

#[miniextendr(noexport)]
pub fn altrep_suits(values: Vec<Suit>) -> Suits {
    Suits(values.into_iter().collect())
}

// endregion

// region: Lazy columns of a non-Clone row

#[miniextendr(noexport)]
pub fn altrep_row_frame(empty: bool) -> miniextendr_api::BuiltDataFrame {
    struct Record {
        id: i32,
        score: Option<i32>,
        label: Option<String>,
        suit: Option<Suit>,
    }
    let rows = std::rc::Rc::new(if empty {
        Vec::new()
    } else {
        vec![
            Record {
                id: 1,
                score: Some(i32::MIN),
                label: Some("first".into()),
                suit: Some(Suit::Hearts),
            },
            Record {
                id: 2,
                score: None,
                label: None,
                suit: None,
            },
            Record {
                id: 3,
                score: Some(5),
                label: Some("last".into()),
                suit: Some(Suit::Clubs),
            },
        ]
    });
    let mut columns = miniextendr_api::NamedListBuilder::new();
    columns.push_field("id", &rows, |r| &r.id);
    columns.push_field("score", &rows, |r| &r.score);
    columns.push_field("label", &rows, |r| &r.label);
    columns.push_field("suit", &rows, |r| &r.suit);
    columns.push("known", vec![true; rows.len()]);
    columns.into_data_frame().unwrap()
}

// endregion
