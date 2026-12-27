//! Attribute shorthand accepts the same helper attrs as its derives (#2024).
#![allow(dead_code)]

use std::cell::RefCell;

use miniextendr_api::{ColumnarFrame, DataFrameRow, IntoR, TryFromList, miniextendr};

#[miniextendr(list)]
#[derive(Clone)]
struct Cfg {
    label: String,
    #[list(skip)]
    cache: RefCell<Option<Vec<u8>>>,
}

/// `list!` imported next to the `#[list(...)]` helper.
mod with_list_macro {
    use miniextendr_api::{IntoList, TryFromList, list, miniextendr};

    #[miniextendr(list)]
    pub struct Mode {
        #[list(skip_read)]
        pub written: bool,
        #[list(skip_write)]
        pub read: Vec<f64>,
    }

    #[derive(IntoList, TryFromList)]
    pub struct Both(#[list(skip)] pub i32, pub i32);

    #[derive(IntoList)]
    pub struct Writer(#[list(skip_write)] pub i32, pub i32);

    #[derive(TryFromList)]
    pub struct Reader(#[list(skip_read)] pub i32, pub i32);

    pub fn macro_call() -> miniextendr_api::BuiltList {
        list!(a = 1i32)
    }
}

#[miniextendr(prefer = "list")]
struct Tuple(i32, #[list(skip)] RefCell<Option<Vec<u8>>>);

#[miniextendr(dataframe)]
#[dataframe(name = "ObsFrame")]
#[derive(Clone, TryFromList)]
struct Obs {
    #[dataframe(rename = "observation_id")]
    id: i32,
    #[dataframe(skip)]
    #[list(skip)]
    cache: RefCell<Option<Vec<u8>>>,
}

#[miniextendr(prefer = "dataframe")]
#[dataframe(name = "PreferredFrame")]
struct Preferred {
    #[dataframe(rename = "weight")]
    value: f64,
}

// A separate derive must still receive its own helpers; Obs's TryFromList
// above consumes list(skip) while dataframe mode consumes dataframe(skip).
#[miniextendr(list)]
#[derive(DataFrameRow)]
#[dataframe(name = "DualFrame")]
struct Dual {
    #[dataframe(rename = "weight")]
    value: f64,
}

#[miniextendr(list)]
struct Container<T> { inner: T }

#[miniextendr(list)]
struct Unit;

#[miniextendr]
fn roundtrip(x: Container<Cfg>) -> Container<Cfg> { x }

fn list_contract<T: IntoR + miniextendr_api::TryFromSexp + TryFrom<miniextendr_api::List, Error = miniextendr_api::from_r::SexpError>>() {}
fn list_reader<T: TryFrom<miniextendr_api::List>>() {}

fn main() {
    list_contract::<Cfg>();
    list_contract::<Tuple>();
    list_contract::<with_list_macro::Mode>();
    list_reader::<with_list_macro::Both>();
    list_reader::<with_list_macro::Reader>();
    let _ = with_list_macro::macro_call;
    list_contract::<Dual>();
    list_contract::<Unit>();
    list_contract::<Container<Tuple>>();
    list_reader::<Obs>();
    let cfg = Cfg {
        label: String::from("label"),
        cache: RefCell::default(),
    };
    let _ = cfg.clone();
    let row = Obs {
        id: 1,
        cache: RefCell::default(),
    };
    let _ = row.clone();
    let _: ObsFrame = ObsFrame::from_rows(vec![row]);
    let _: PreferredFrame = PreferredFrame::from_rows(vec![Preferred { value: 1.0 }]);
    let _: DualFrame = DualFrame::from_rows(vec![Dual { value: 2.0 }]);
}
