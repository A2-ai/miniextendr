//! A data frame read by serde keeps its columns, factor levels and strings
//! until the row that borrows from them is read, whatever the callbacks of its
//! ALTREP columns do to the frame.
#![cfg(feature = "serde")]

use crate::r_test_utils;
use crate::scripted_altrep::{
    Elements, Integers, Strings, Trap, attach, make_factor, trapped_string,
    with_and_without_gctorture, witness,
};

use miniextendr_api::altrep_traits::{AltString, AltVec, Altrep};
use miniextendr_api::protect_headroom::{protect_stack_depth, with_protect_headroom};
use miniextendr_api::serde::{dataframe_to_vec, dataframe_to_vec_collated};
use miniextendr_api::{IntoR, OwnedProtect, R_xlen_t, SEXP, SexpExt, sys};
use serde::de::{Deserialize, Deserializer, Error, MapAccess, Visitor};
use std::cell::Cell;
use std::rc::{Rc, Weak};

/// A data frame of `columns`, `nrow` rows long.
fn frame(columns: &[(&str, SEXP)], nrow: i32) -> OwnedProtect {
    let frame = unsafe { OwnedProtect::new(SEXP::alloc_list(columns.len().try_into().unwrap())) };
    let names: Vec<_> = columns.iter().map(|(name, _)| *name).collect();
    for (i, (_, column)) in (0..).zip(columns) {
        frame.set_vector_elt(i, *column);
    }
    let names = unsafe { OwnedProtect::new(names.into_sexp()) };
    frame.set_names(names.get());
    let rows = unsafe { OwnedProtect::new(vec![i32::MIN, -nrow].into_sexp()) };
    frame.set_attr(SEXP::symbol("row.names"), rows.get());
    let class = unsafe { OwnedProtect::new("data.frame".into_sexp()) };
    frame.set_class(class.get());
    frame
}

fn count(owners: &Weak<()>) -> i32 {
    owners.strong_count().try_into().unwrap()
}

/// Reads `text` as a borrowed string and holds it while it reads `owners`, as
/// serde's buffer for an internally tagged enum does. `owners` counts what
/// keeps `text` alive, so this never looks at a string that is gone.
#[derive(Debug, PartialEq)]
struct Held(String);

impl<'de> Deserialize<'de> for Held {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Row;
        impl<'de> Visitor<'de> for Row {
            type Value = Held;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a row with text and owners")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Held, A::Error> {
                let (mut text, mut owners) = (None::<&'de str>, 0);
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "text" => text = Some(map.next_value()?),
                        _ => owners = map.next_value::<i32>()?,
                    }
                }
                match (text, owners) {
                    (_, 0) => Err(A::Error::custom("R collected the borrowed text")),
                    (Some(text), _) => Ok(Held(text.to_owned())),
                    (None, _) => Err(A::Error::missing_field("text")),
                }
            }
        }
        deserializer.deserialize_map(Row)
    }
}

#[test]
fn a_borrowed_string_outlives_the_callbacks_of_later_columns() {
    with_and_without_gctorture(|| {
        for source in ["levels", "lazy levels", "column", "lazy column"] {
            let (alive, seen) = witness();
            let text = if source.starts_with("lazy") {
                Strings {
                    len: Box::new(|| 1),
                    elt: Box::new(|_| Some("Fast")),
                }
                .into_sexp()
            } else {
                "Fast".into_sexp()
            };
            let text = unsafe { OwnedProtect::new(text) };
            attach(text.get(), alive);
            let column = unsafe { OwnedProtect::new(1_i32.into_sexp()) };
            let factor = source.ends_with("levels");
            if factor {
                make_factor(column.get(), text.get());
            }

            let trap = Trap::default();
            let owners = Integers {
                len: Box::new(|| 1),
                elt: {
                    let (trap, seen) = (trap.clone(), seen.clone());
                    Box::new(move |_| {
                        trap.spring();
                        count(&seen)
                    })
                },
            };
            let owners = unsafe { OwnedProtect::new(owners.into_sexp()) };
            let first = if factor { column.get() } else { text.get() };
            // The frame is the only owner of the text from here on.
            let input = frame(&[("text", first), ("owners", owners.get())], 1);
            let root = miniextendr_api::Preserved::new(input.get());
            drop((input, owners, column, text));
            unsafe { sys::R_gc() };
            assert_eq!(count(&seen), 1, "{source}");

            let x = root.as_sexp();
            trap.set(move || match factor {
                true => x.vector_elt(0).set_levels(SEXP::nil()),
                false => x.set_vector_elt(0, SEXP::nil()),
            });
            assert_eq!(
                dataframe_to_vec::<Held>(x).map_err(|e| e.to_string()),
                Ok(vec![Held("Fast".into())]),
                "{source}"
            );
            unsafe { sys::R_gc() };
            assert_eq!(count(&seen), 0, "{source} was kept after the conversion");
        }
    });
}

#[test]
fn an_internally_tagged_enum_buffers_a_label_across_a_callback() {
    thread_local! {
        /// What the callback counted: owners of the levels.
        static OWNERS: Cell<i32> = const { Cell::new(-1) };
    }

    /// Text that serde hands over after it has read every column of the enum.
    /// Doesn't look at the text when the callback saw that R collected it.
    #[derive(Debug, PartialEq)]
    struct Buffered(String);
    impl<'de> Deserialize<'de> for Buffered {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let text = <&'de str>::deserialize(deserializer)?;
            match OWNERS.get() {
                1 => Ok(Self(text.to_owned())),
                -1 => Err(D::Error::custom("serde didn't buffer the text")),
                _ => Err(D::Error::custom("R collected the buffered text")),
            }
        }
    }

    #[derive(Debug, PartialEq, serde::Deserialize)]
    #[serde(tag = "kind")]
    enum Action {
        Run { mode: Buffered, owners: i32 },
    }
    #[derive(Debug, PartialEq, serde::Deserialize)]
    struct Row {
        id: i32,
        action: Action,
    }

    with_and_without_gctorture(|| {
        let (alive, seen) = witness();
        let levels = unsafe { OwnedProtect::new("Fast".into_sexp()) };
        attach(levels.get(), alive);
        let mode = unsafe { OwnedProtect::new(1_i32.into_sexp()) };
        make_factor(mode.get(), levels.get());
        let trap = Trap::default();
        let owners = Integers {
            len: Box::new(|| 1),
            elt: {
                let (trap, seen) = (trap.clone(), seen.clone());
                Box::new(move |_| {
                    trap.spring();
                    OWNERS.set(count(&seen));
                    OWNERS.get()
                })
            },
        };
        let owners = unsafe { OwnedProtect::new(owners.into_sexp()) };
        let id = unsafe { OwnedProtect::new(7_i32.into_sexp()) };
        let kind = unsafe { OwnedProtect::new("Run".into_sexp()) };
        let input = frame(
            &[
                ("id", id.get()),
                ("action_kind", kind.get()),
                ("action_mode", mode.get()),
                ("action_owners", owners.get()),
            ],
            1,
        );
        let root = miniextendr_api::Preserved::new(input.get());
        drop((input, kind, id, owners, mode, levels));
        let x = root.as_sexp();
        trap.set(move || x.vector_elt(2).set_levels(SEXP::nil()));
        assert_eq!(
            dataframe_to_vec::<Row>(x).map_err(|e| e.to_string()),
            Ok(vec![Row {
                id: 7,
                action: Action::Run {
                    mode: Buffered("Fast".into()),
                    owners: 1
                }
            }])
        );
    });
}

#[test]
fn levels_survive_the_callback_that_detaches_them() {
    #[derive(Debug, PartialEq, serde::Deserialize)]
    struct Text {
        x: String,
    }
    #[derive(Debug, PartialEq, serde::Deserialize)]
    struct Optional {
        x: Option<String>,
    }
    #[derive(Debug, PartialEq, serde::Deserialize)]
    struct Letter {
        x: char,
    }
    #[derive(Debug, PartialEq, serde::Deserialize)]
    enum Tagged {
        F { n: i32 },
    }

    /// Reads a frame with the factor column `x`, whose levels detach
    /// themselves when their length is read.
    fn read<T>(read: impl FnOnce(SEXP) -> T) -> T {
        let trap = Trap::default();
        let (levels, seen) = trapped_string("F", &trap);
        let codes = unsafe { OwnedProtect::new(1_i32.into_sexp()) };
        make_factor(codes.get(), levels.get());
        let n = unsafe { OwnedProtect::new(3_i32.into_sexp()) };
        let input = frame(&[("x", codes.get()), ("n", n.get())], 1);
        let root = miniextendr_api::Preserved::new(input.get());
        drop((input, n, codes, levels));
        let x = root.as_sexp();
        trap.set(move || x.vector_elt(0).set_levels(SEXP::nil()));
        let value = read(x);
        assert!(x.vector_elt(0).get_levels().is_nil(), "the trap ran");
        unsafe { sys::R_gc() };
        assert_eq!(count(&seen), 0);
        value
    }

    with_and_without_gctorture(|| {
        let expected = Text { x: "F".into() };
        assert_eq!(read(dataframe_to_vec::<Text>).unwrap(), [expected]);
        let expected = Optional {
            x: Some("F".into()),
        };
        assert_eq!(read(dataframe_to_vec::<Optional>).unwrap(), [expected]);
        let expected = Letter { x: 'F' };
        assert_eq!(read(dataframe_to_vec::<Letter>).unwrap(), [expected]);
        assert_eq!(
            read(|x| dataframe_to_vec_collated::<Tagged>(x, "x")).unwrap(),
            [Tagged::F { n: 3 }]
        );
    });
}

#[test]
fn a_conversion_reads_the_levels_the_factor_had_when_it_began() {
    #[derive(Debug, PartialEq, serde::Deserialize)]
    struct Text {
        x: String,
    }
    #[derive(Debug, PartialEq, serde::Deserialize)]
    struct Optional {
        x: Option<String>,
    }

    fn read<T>(read: impl Fn(SEXP) -> T) -> [T; 2] {
        let trap = Trap::default();
        let codes = Integers {
            len: Box::new(|| 2),
            elt: {
                let trap = trap.clone();
                Box::new(move |_| {
                    trap.spring();
                    1
                })
            },
        };
        let codes = unsafe { OwnedProtect::new(codes.into_sexp()) };
        let levels = unsafe { OwnedProtect::new("Fast".into_sexp()) };
        make_factor(codes.get(), levels.get());
        let input = frame(&[("x", codes.get())], 2);
        let x = input.get();
        trap.set(move || {
            let replacement = unsafe { OwnedProtect::new("Safe".into_sexp()) };
            x.vector_elt(0).set_levels(replacement.get());
        });
        [read(x), read(x)]
    }

    with_and_without_gctorture(|| {
        let text = |x: &str| vec![Text { x: x.into() }, Text { x: x.into() }];
        assert_eq!(
            read(|x| dataframe_to_vec::<Text>(x).unwrap()),
            [text("Fast"), text("Safe")]
        );
        let optional = |x: &str| {
            [(); 2]
                .map(|()| Optional { x: Some(x.into()) })
                .into_iter()
                .collect::<Vec<_>>()
        };
        assert_eq!(
            read(|x| dataframe_to_vec::<Optional>(x).unwrap()),
            [optional("Fast"), optional("Safe")]
        );
    });
}

#[test]
fn a_column_a_lazy_frame_computes_lives_through_the_row() {
    with_and_without_gctorture(|| {
        // The last column computed for `text`, and how often that happened.
        let last: Rc<Cell<Option<Weak<()>>>> = Rc::default();
        let reads = Rc::new(Cell::new(0));
        let columns = Elements {
            len: 2,
            elt: {
                let (last, reads) = (last.clone(), reads.clone());
                Box::new(move |i| {
                    if i == 0 {
                        let (alive, seen) = witness();
                        let text = unsafe { OwnedProtect::new("Fast".into_sexp()) };
                        attach(text.get(), alive);
                        last.set(Some(seen));
                        reads.set(reads.get() + 1);
                        return text.get();
                    }
                    let last = last.clone();
                    let owners = Integers {
                        len: Box::new(|| 1),
                        elt: Box::new(move |_| {
                            unsafe { sys::R_gc() };
                            let seen = last.take().unwrap();
                            let owners = count(&seen);
                            last.set(Some(seen));
                            owners
                        }),
                    };
                    owners.into_sexp()
                })
            },
        };
        let input = unsafe { OwnedProtect::new(columns.into_sexp()) };
        let names = unsafe { OwnedProtect::new(vec!["text", "owners"].into_sexp()) };
        input.set_names(names.get());
        let rows = unsafe { OwnedProtect::new(vec![i32::MIN, -1].into_sexp()) };
        input.set_attr(SEXP::symbol("row.names"), rows.get());
        let class = unsafe { OwnedProtect::new("data.frame".into_sexp()) };
        input.set_class(class.get());
        assert_eq!(
            dataframe_to_vec::<Held>(input.get()).map_err(|e| e.to_string()),
            Ok(vec![Held("Fast".into())])
        );
        assert_eq!(reads.get(), 1, "the column is computed once");
    });
}

/// A character vector that keeps none of the strings it returns.
#[derive(miniextendr_api::AltrepString)]
#[altrep(manual, no_lowlevel, class = "UnkeptFrameStrings")]
struct Unkept;

impl Altrep for Unkept {
    fn length(_: SEXP) -> R_xlen_t {
        5_000
    }
}
impl AltVec for Unkept {}
impl AltString for Unkept {
    fn elt(_: SEXP, i: R_xlen_t) -> SEXP {
        SEXP::charsxp(&unkept(i))
    }
}
miniextendr_api::impl_inferbase_string!(Unkept);

fn unkept(i: R_xlen_t) -> String {
    format!("row-{i:04}-{}", "x".repeat(300))
}

#[test]
fn unkept_strings_live_through_their_row_without_a_stack_entry_each() {
    /// Holds the strings of three columns, collects every `GC` rows, then
    /// compares the strings.
    #[derive(Debug)]
    struct Row<const GC: usize>(usize);
    impl<'de, const GC: usize> Deserialize<'de> for Row<GC> {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            #[derive(serde::Deserialize)]
            struct Cells<'a> {
                a: &'a str,
                b: &'a str,
                c: &'a str,
            }
            thread_local!(static ROW: Cell<usize> = const { Cell::new(0) });
            let row = Cells::deserialize(deserializer)?;
            let i = ROW.replace(ROW.get() + 1) % 5_000;
            if i.is_multiple_of(GC) {
                unsafe { sys::R_gc() };
                // Reuse what R has freed, so a collected string shows.
                for i in 0..2_000 {
                    SEXP::charsxp(&format!("other-{i}-{}", "z".repeat(300)));
                }
            }
            let expected = unkept(i.try_into().unwrap());
            for text in [row.a, row.b, row.c] {
                if text != expected {
                    return Err(D::Error::custom(format!("row {i} lost a string")));
                }
            }
            Ok(Row(i))
        }
    }

    r_test_utils::with_r_thread(|| {
        let a = unsafe { OwnedProtect::new(Unkept.into_sexp()) };
        // One of the three is a factor with levels that keep nothing.
        let b = unsafe { OwnedProtect::new((1..=5_000).collect::<Vec<i32>>().into_sexp()) };
        make_factor(b.get(), a.get());
        let input = frame(&[("a", a.get()), ("b", b.get()), ("c", a.get())], 5_000);
        let depth = protect_stack_depth();
        let rows = with_protect_headroom(1_000, || {
            dataframe_to_vec::<Row<500>>(input.get()).map_err(|e| e.to_string())
        });
        assert!(rows.unwrap().iter().map(|row| row.0).eq(0..5_000));
        assert_eq!(protect_stack_depth(), depth);
    });
}
