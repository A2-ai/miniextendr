//! The containers of a `#[derive(RFactor)]` enum convert as factors with
//! the type's levels (#2365, #2367). A plain `MatchArg` enum stays character.

use crate::r_test_utils;

use miniextendr_api::factor::build_factor_with_levels;
use miniextendr_api::gc_protect::OwnedProtect;
use miniextendr_api::{
    FactorCodes, IntoR, MatchArg, RFactor, RNativeType, SEXP, SexpExt, TryFromSexp,
};

#[test]
fn reading_codes_is_explicit_and_preserves_na() {
    r_test_utils::with_r_thread(|| {
        let factor = unsafe {
            OwnedProtect::new(build_factor_with_levels(&[2, i32::R_NA, 1, 2], &["z", "a"]))
        };
        let codes = FactorCodes::try_from_sexp(factor.get()).unwrap();
        assert_eq!(codes.0, [Some(2), None, Some(1), Some(2)]);
        assert!(Vec::<i32>::try_from_sexp(factor.get()).is_err());
        assert!(Vec::<Option<i32>>::try_from_sexp(factor.get()).is_err());
        let plain = unsafe { OwnedProtect::new(vec![0i32, -1, i32::R_NA].into_sexp()) };
        assert_eq!(
            FactorCodes::try_from_sexp(plain.get()).unwrap().0,
            [Some(0), Some(-1), None]
        );
        let empty = unsafe { OwnedProtect::new(build_factor_with_levels(&[], &["z"])) };
        assert!(
            FactorCodes::try_from_sexp(empty.get())
                .unwrap()
                .0
                .is_empty()
        );
        let text = unsafe { OwnedProtect::new("x".into_sexp()) };
        let error = FactorCodes::try_from_sexp(text.get()).unwrap_err();
        assert_eq!(error.r_reason(true), "got character");
        assert_eq!(error.r_reason(false), "expected integer, got character");
    });
}

#[test]
fn compact_integer_codes_are_owned_after_the_input_is_released() {
    use miniextendr_api::expression::r_eval_str_global;

    r_test_utils::with_r_thread(|| unsafe {
        let compact = OwnedProtect::new(r_eval_str_global("1:4").unwrap());
        assert!(compact.get().is_altrep());
        let codes = FactorCodes::try_from_sexp(compact.get()).unwrap();
        drop(compact);
        r_eval_str_global("gc()").unwrap();
        assert_eq!(codes.0, [Some(1), Some(2), Some(3), Some(4)]);
    });
}

#[derive(Copy, Clone, Debug, PartialEq, RFactor)]
enum Color {
    Red,
    Green,
    Blue,
}

#[test]
fn factor_regions_keep_source_positions_and_skip_unrequested_invalid_codes() {
    use miniextendr_api::{RVector, sys};
    r_test_utils::with_r_thread(|| unsafe {
        let mut codes = [1; 600];
        codes[0] = 9;
        codes[255] = 0;
        codes[256] = i32::R_NA;
        codes[513] = 0;
        let factor = OwnedProtect::new(build_factor_with_levels(&codes, &["Red", "Green", "Blue"]));
        let x = factor.get();
        let required = RVector::<Color>::try_from_sexp(x).unwrap();
        let optional = RVector::<Option<Color>>::try_from_sexp(x).unwrap();
        assert_eq!(
            optional.try_copy(256..258).unwrap(),
            [None, Some(Color::Red)]
        );
        let errors = required.try_copy(1..).unwrap_err().r_reason(false);
        assert_eq!(
            errors,
            "code 0 is not a level of the factor (elements 256, 514); NA is not allowed (element 257)"
        );
        assert_eq!(
            optional.try_copy(1..).unwrap_err().r_reason(false),
            "code 0 is not a level of the factor (elements 256, 514)"
        );
        for (eager, reader) in [
            (
                Vec::<Color>::try_from_sexp(x).unwrap_err(),
                Vec::try_from(&required).unwrap_err(),
            ),
            (
                Vec::<Option<Color>>::try_from_sexp(x).unwrap_err(),
                Vec::try_from(&optional).unwrap_err(),
            ),
        ] {
            assert_eq!(eager.r_reason(false), reader.r_reason(false));
        }
        let compact =
            OwnedProtect::new(miniextendr_api::expression::r_eval_str_global("1:600").unwrap());
        assert_eq!(
            FactorCodes::try_from_sexp(compact.get()).unwrap().0[599],
            Some(600)
        );
        assert!(sys::DATAPTR_OR_NULL(compact.get()).is_null());
    });
}

/// Interaction factor: levels `Small.Red`, `Small.Green`, ... (outer slowest).
#[derive(Copy, Clone, Debug, PartialEq, RFactor)]
#[r_factor(interaction = ["Red", "Green", "Blue"])]
enum SizedColor {
    Small(Color),
    Large(Color),
}

#[derive(Copy, Clone, Debug, PartialEq, MatchArg)]
enum Mode {
    Fast,
    Safe,
}

/// The factor's codes and its levels.
fn codes_and_levels(sexp: SEXP) -> (Vec<i32>, Vec<String>) {
    assert!(sexp.is_factor(), "not a factor");
    let codes = unsafe { sexp.as_slice::<i32>() }.to_vec();
    let levels = sexp.get_levels();
    let levels = (0..levels.len())
        .map(|i| levels.string_elt_str(i as isize).unwrap().to_string())
        .collect();
    (codes, levels)
}

fn color_levels() -> Vec<String> {
    ["Red", "Green", "Blue"].map(String::from).to_vec()
}

#[test]
fn optional_enum_values_keep_their_representation() {
    r_test_utils::with_r_thread(|| unsafe {
        let color = OwnedProtect::new(Some(Color::Green).try_into_sexp().unwrap());
        assert_eq!(codes_and_levels(color.get()), (vec![2], color_levels()));
        let missing = OwnedProtect::new(None::<Color>.try_into_sexp_unchecked().unwrap());
        assert_eq!(
            codes_and_levels(missing.get()),
            (vec![i32::R_NA], color_levels())
        );
        assert_eq!(Option::<Color>::try_from_sexp(missing.get()).unwrap(), None);

        let choice = OwnedProtect::new(Some(Mode::Safe).into_sexp_unchecked());
        assert_eq!(String::try_from_sexp(choice.get()).unwrap(), "Safe");
        let blank = OwnedProtect::new(None::<Mode>.into_sexp());
        assert!(blank.get().string_elt(0).is_na_string());
        assert!(None::<&Color>.into_sexp().is_nil());
        assert!(None::<[Color; 3]>.into_sexp().is_nil());
    });
}

#[test]
fn enum_arrays_keep_levels_and_accept_typed_empty_inputs() {
    r_test_utils::with_r_thread(|| unsafe {
        let values = [
            SizedColor::Small(Color::Blue),
            SizedColor::Large(Color::Red),
        ];
        let factor = OwnedProtect::new(values.into_sexp_unchecked());
        assert_eq!(
            <[SizedColor; 2]>::try_from_sexp(factor.get()).unwrap(),
            values
        );
        assert!(<[i32; 2]>::try_from_sexp(factor.get()).is_err());
        assert_eq!(codes_and_levels(factor.get()).0, [3, 4]);

        let colors = OwnedProtect::new([Color::Red; 0].into_sexp());
        assert_eq!(codes_and_levels(colors.get()), (vec![], color_levels()));
        assert_eq!(<[Color; 0]>::try_from_sexp(colors.get()).unwrap(), []);
        let choices = OwnedProtect::new([Mode::Fast; 0].into_sexp());
        assert_eq!(
            <[Mode; 0]>::try_from_sexp_unchecked(choices.get()).unwrap(),
            []
        );
        assert!(<[Mode; 0]>::try_from_sexp(SEXP::nil()).is_err());
    });
}

#[test]
fn vec_and_boxed_slice_are_factors() {
    r_test_utils::with_r_thread(|| {
        let values = vec![Color::Blue, Color::Red, Color::Blue];
        let expected = (vec![3, 1, 3], color_levels());

        let vec = unsafe { OwnedProtect::new(values.clone().into_sexp()) };
        assert_eq!(codes_and_levels(vec.get()), expected);

        let boxed = unsafe { OwnedProtect::new(values.clone().into_boxed_slice().into_sexp()) };
        assert_eq!(codes_and_levels(boxed.get()), expected);

        let some = unsafe { OwnedProtect::new(Some(values).into_sexp()) };
        assert_eq!(codes_and_levels(some.get()), expected);

        // An empty vector keeps every level.
        let empty = unsafe { OwnedProtect::new(Vec::<Color>::new().into_sexp()) };
        assert_eq!(codes_and_levels(empty.get()), (vec![], color_levels()));
    });
}

#[test]
fn vec_of_options_is_a_factor_with_na() {
    r_test_utils::with_r_thread(|| {
        let values = vec![Some(Color::Green), None, Some(Color::Red)];
        let factor = unsafe { OwnedProtect::new(values.into_sexp()) };
        assert_eq!(
            codes_and_levels(factor.get()),
            (vec![2, i32::R_NA, 1], color_levels())
        );
    });
}

#[test]
fn interaction_vec_is_a_factor_of_the_combined_levels() {
    r_test_utils::with_r_thread(|| {
        let values = vec![
            SizedColor::Large(Color::Green),
            SizedColor::Small(Color::Blue),
        ];
        let factor = unsafe { OwnedProtect::new(values.clone().into_sexp()) };
        let (codes, levels) = codes_and_levels(factor.get());
        assert_eq!(codes, vec![5, 3]);
        assert_eq!(levels, SizedColor::CHOICES);

        let back = Vec::<SizedColor>::try_from_sexp(factor.get()).unwrap();
        assert_eq!(back, values);
    });
}

#[test]
fn containers_read_a_factor() {
    r_test_utils::with_r_thread(|| {
        let factor = unsafe {
            OwnedProtect::new(build_factor_with_levels(
                &[2, 3, 1],
                &["Red", "Green", "Blue"],
            ))
        };
        let expected = vec![Color::Green, Color::Blue, Color::Red];
        assert_eq!(Vec::<Color>::try_from_sexp(factor.get()).unwrap(), expected);
        assert_eq!(
            Box::<[Color]>::try_from_sexp(factor.get()).unwrap(),
            expected.clone().into_boxed_slice()
        );
        assert_eq!(
            Vec::<Option<Color>>::try_from_sexp(factor.get()).unwrap(),
            expected.into_iter().map(Some).collect::<Vec<_>>()
        );

        // What a container writes reads back unchanged.
        let values = vec![Some(Color::Blue), None];
        let written = unsafe { OwnedProtect::new(values.clone().into_sexp()) };
        assert_eq!(
            Vec::<Option<Color>>::try_from_sexp(written.get()).unwrap(),
            values
        );
    });
}

#[test]
fn option_reads_a_scalar_factor_and_na() {
    r_test_utils::with_r_thread(|| {
        let blue = unsafe { OwnedProtect::new(Color::Blue.into_sexp()) };
        assert_eq!(
            Option::<Color>::try_from_sexp(blue.get()).unwrap(),
            Some(Color::Blue)
        );

        let na = unsafe {
            OwnedProtect::new(build_factor_with_levels(
                &[i32::R_NA],
                &["Red", "Green", "Blue"],
            ))
        };
        assert_eq!(Option::<Color>::try_from_sexp(na.get()).unwrap(), None);
        assert_eq!(Option::<Color>::try_from_sexp(SEXP::nil()).unwrap(), None);
        let plain_na = unsafe { OwnedProtect::new(Option::<bool>::None.into_sexp()) };
        assert_eq!(
            Option::<Color>::try_from_sexp(plain_na.get()).unwrap(),
            None
        );

        let two = unsafe {
            OwnedProtect::new(build_factor_with_levels(&[1, 2], &["Red", "Green", "Blue"]))
        };
        assert!(Option::<Color>::try_from_sexp(two.get()).is_err());
    });
}

#[test]
fn containers_refuse_what_the_scalar_refuses() {
    r_test_utils::with_r_thread(|| {
        // Not a factor.
        let text = unsafe { OwnedProtect::new(vec!["Red".to_string()].into_sexp()) };
        assert!(Vec::<Color>::try_from_sexp(text.get()).is_err());
        assert!(Vec::<Option<Color>>::try_from_sexp(text.get()).is_err());
        assert!(Option::<Color>::try_from_sexp(text.get()).is_err());

        // Other levels.
        let other = unsafe { OwnedProtect::new(build_factor_with_levels(&[1], &["Red", "Green"])) };
        assert!(Vec::<Color>::try_from_sexp(other.get()).is_err());

        // `NA` in a `Vec<T>` is reported with every other failing element.
        let bad = unsafe {
            OwnedProtect::new(build_factor_with_levels(
                &[i32::R_NA, 1, 4],
                &["Red", "Green", "Blue"],
            ))
        };
        let error = Vec::<Color>::try_from_sexp(bad.get())
            .unwrap_err()
            .to_string();
        for reason in ["NA is not allowed", "code 4 is not a level"] {
            assert!(error.contains(reason), "{error}");
        }
    });
}

#[test]
fn match_arg_vec_stays_character() {
    r_test_utils::with_r_thread(|| {
        let modes = unsafe { OwnedProtect::new(vec![Mode::Safe, Mode::Fast].into_sexp()) };
        let modes = modes.get();
        assert!(!modes.is_factor());
        assert_eq!(modes.string_elt_str(0), Some("Safe"));
        assert_eq!(modes.string_elt_str(1), Some("Fast"));
    });
}

#[test]
fn lazy_enum_vec_keeps_the_allocation_and_round_trips_without_copy_or_clone() {
    use miniextendr_api::{Altrep, IntoRAltrep, altrep_data1_as, sys};

    #[derive(Debug, PartialEq, RFactor)]
    enum Rank {
        Gold,
        Silver,
    }
    #[derive(Debug, PartialEq, MatchArg)]
    enum Speed {
        Slow,
        Fast,
    }

    r_test_utils::with_r_thread(|| unsafe {
        let values = vec![Rank::Silver, Rank::Gold];
        let original = values.as_ptr();
        let x = OwnedProtect::new(Altrep(values).into_sexp());
        assert!(x.get().is_altrep() && x.get().is_factor());
        let source = altrep_data1_as::<Vec<Rank>>(x.get()).unwrap();
        assert_eq!(source.borrow().as_ptr(), original);
        assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
        assert_eq!(x.get().integer_elt(0), 2);
        assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
        let vector = miniextendr_api::RVector::<Rank>::try_from_sexp(x.get()).unwrap();
        assert_eq!(vector.try_with_slice(|s| s.as_ptr()).unwrap(), original);
        assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
        let ranks = <[Rank; 2]>::try_from_sexp(x.get()).unwrap();
        let eager = OwnedProtect::new(ranks.as_slice().into_sexp());
        assert_eq!(ranks, [Rank::Silver, Rank::Gold]);
        assert_eq!(codes_and_levels(eager.get()).0, [2, 1]);
        let y = OwnedProtect::new(ranks.into_sexp_unchecked());
        assert_eq!(codes_and_levels(y.get()).1, ["Gold", "Silver"]);

        x.get().set_integer_elt(0, 1);
        assert_eq!(vector.get(0).unwrap(), Rank::Gold);
        vector
            .try_with_slice(|s| assert_eq!(s, [Rank::Gold, Rank::Gold]))
            .unwrap();

        let modes = vec![Speed::Fast, Speed::Slow];
        let ptr = modes.as_ptr();
        let x = OwnedProtect::new(modes.into_sexp_altrep_unchecked());
        assert!(x.get().is_altrep() && !x.get().is_factor());
        assert_eq!(
            altrep_data1_as::<Vec<Speed>>(x.get())
                .unwrap()
                .borrow()
                .as_ptr(),
            ptr
        );
        let modes = <[Speed; 2]>::try_from_sexp(x.get()).unwrap();
        let eager = OwnedProtect::new(modes.as_slice().into_sexp());
        assert_eq!(modes, [Speed::Fast, Speed::Slow]);
        assert_eq!(eager.get().string_elt_str(0), Some("Fast"));
        let vector = miniextendr_api::RVector::<Speed>::try_from_sexp(x.get()).unwrap();
        assert_eq!(vector.try_with_slice(|s| s.as_ptr()).unwrap(), ptr);
        x.get().set_string_elt(0, eager.get().string_elt(1));
        vector
            .try_with_slice(|s| assert_eq!(s, [Speed::Slow, Speed::Slow]))
            .unwrap();
        let empty = OwnedProtect::new(Vec::<Rank>::new().into_sexp_altrep());
        assert_eq!(codes_and_levels(empty.get()).1, ["Gold", "Silver"]);
        assert_eq!(<[Rank; 0]>::try_from_sexp(empty.get()).unwrap(), []);
    });
}

#[test]
fn factor_payload_and_levels_survive_gc_during_direct_encoding() {
    use miniextendr_api::factor::{FactorOptionVec, FactorVec, UnitEnumFactor};

    #[derive(Debug, PartialEq)]
    struct Level(i32);
    impl UnitEnumFactor for Level {
        const FACTOR_LEVELS: &'static [&'static str] = &["low", "high", "unused"];
        fn to_factor_index(&self) -> i32 {
            unsafe { miniextendr_api::sys::R_gc() };
            self.0
        }
        fn from_factor_index(code: i32) -> Option<Self> {
            (1..=3).contains(&code).then_some(Self(code))
        }
    }

    r_test_utils::with_r_thread(|| unsafe {
        let x = OwnedProtect::new(FactorVec(vec![Level(2), Level(1)]).into_sexp());
        assert_eq!(
            FactorVec::<Level>::try_from_sexp(x.get()).unwrap().0,
            [Level(2), Level(1)]
        );
        let y = OwnedProtect::new(
            FactorOptionVec(vec![Some(Level(1)), None, Some(Level(2))]).into_sexp(),
        );
        assert_eq!(
            FactorOptionVec::<Level>::try_from_sexp(y.get()).unwrap().0,
            [Some(Level(1)), None, Some(Level(2))]
        );
        assert_eq!(y.get().get_levels().string_elt_str(2), Some("unused"));
    });
}

#[test]
fn choice_readers_keep_original_levels_during_a_code_callback() {
    use miniextendr_api::{RVector, match_arg, sys};
    use std::{
        cell::Cell,
        rc::{Rc, Weak},
    };

    r_test_utils::with_r_thread(|| {
        let class = unsafe { OwnedProtect::new("factor".into_sexp()) };
        for path in ["scalar", "vector", "array", "indexed"] {
            let owner = Rc::new("Fast");
            let alive = Rc::downgrade(&owner);
            let levels = RVector::<String>::indexed_fn(1, move |_| owner.to_string()).unwrap();
            let codes = Rc::new_cyclic(|this: &Weak<RVector<i32>>| {
                let factor = this.clone();
                let original = alive.clone();
                let replaced = Cell::new(false);
                RVector::indexed_fn(1, move |_| {
                    if !replaced.replace(true) {
                        let replacement = unsafe { OwnedProtect::new("Safe".into_sexp()) };
                        factor
                            .upgrade()
                            .unwrap()
                            .as_sexp()
                            .set_levels(replacement.get());
                        unsafe { sys::R_gc() };
                        // Fail without dereferencing a stale level if its root regresses.
                        if original.upgrade().is_none() {
                            return i32::MIN;
                        }
                    }
                    1
                })
                .unwrap()
            });
            let x = codes.as_sexp();
            x.set_levels(levels.as_sexp());
            x.set_class(class.get());
            drop(levels);
            match path {
                "scalar" => assert_eq!(Mode::try_from_sexp(x).unwrap(), Mode::Fast),
                "vector" => assert_eq!(
                    match_arg::match_arg_vec_from_sexp::<Mode>(x).unwrap(),
                    [Mode::Fast]
                ),
                "array" => assert_eq!(
                    match_arg::match_arg_array_from_sexp::<Mode, 1>(x).unwrap(),
                    [Mode::Fast]
                ),
                _ => {
                    let view = RVector::<Option<Mode>>::try_from_sexp(x).unwrap();
                    assert_eq!(view.get(0).unwrap(), Some(Mode::Fast));
                    assert_eq!(view.get(0).unwrap(), Some(Mode::Safe));
                }
            }
            unsafe { sys::R_gc() };
            assert!(alive.upgrade().is_none(), "{path} retained detached levels");
        }
    });
}

#[test]
fn factor_validation_keeps_the_level_table_during_label_callbacks() {
    use miniextendr_api::{RVector, sys};
    use std::rc::Rc;

    r_test_utils::with_r_thread(|| {
        let codes = Rc::new(RVector::<i32>::indexed_fn(1, |_| 2).unwrap());
        let factor = Rc::downgrade(&codes);
        let levels = RVector::<String>::indexed_fn(3, move |i| {
            if i == 0 {
                factor.upgrade().unwrap().as_sexp().set_levels(SEXP::nil());
                unsafe { sys::R_gc() };
            }
            Color::CHOICES[i].to_owned()
        })
        .unwrap();
        let x = codes.as_sexp();
        x.set_levels(levels.as_sexp());
        let class = unsafe { OwnedProtect::new("factor".into_sexp()) };
        x.set_class(class.get());
        drop(levels);
        assert_eq!(Color::try_from_sexp(x).unwrap(), Color::Green);
        assert!(x.get_levels().is_nil());
    });
}
