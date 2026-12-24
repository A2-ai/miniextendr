//! Values of optional features that stand for one R element or one vector.

#[cfg(feature = "bitvec")]
#[test]
fn bit_vectors() {
    use miniextendr_api::bitvec_impl::{BitVec, Lsb0, Msb0};

    super::check(|c| {
        macro_rules! rows {
            ($order:ty) => {{
                type Bits = BitVec<u8, $order>;
                let bits =
                    || Bits::from_iter([true, false, false, true, true, false, true, false, true]);
                let src = "c(TRUE, FALSE, FALSE, TRUE, TRUE, FALSE, TRUE, FALSE, TRUE)";
                c.both(src, bits());
                c.both("logical()", Bits::new());
                c.refuses::<Bits>(
                    "c(TRUE, NA)",
                    "invalid value: NA is not allowed (element 2)",
                );
                c.refuses::<Bits>("1L", "type mismatch: expected LGLSXP, got INTSXP");
                c.both(src, Some(bits()));
                c.both("logical()", Some(Bits::new()));
                c.both::<Option<Bits>>("NULL", None);
                // Only `NULL` is missing: a lone `NA` is a missing bit.
                c.refuses::<Option<Bits>>("NA", "invalid value: NA is not allowed (element 1)");
            }};
        }
        rows!(Lsb0);
        rows!(Msb0);
    });
}

#[cfg(feature = "num-complex")]
#[test]
fn complex_numbers() {
    use miniextendr_api::num_complex_impl::Complex;

    super::check(|c| {
        type C = Complex<f64>;
        let z = C::new;
        c.both("1+2i", z(1.0, 2.0));
        c.refuses::<C>("NA_complex_", "unexpected NA value in CPLXSXP");
        c.refuses::<C>("complex()", "length mismatch: expected 1, got 0");
        c.refuses::<C>("1", "type mismatch: expected CPLXSXP, got REALSXP");

        c.both("1-2i", Some(z(1.0, -2.0)));
        c.both::<Option<C>>("NA_complex_", None);
        c.reads::<Option<C>>("NULL", &None);
        c.refuses::<Option<C>>("1", "type mismatch: expected CPLXSXP, got REALSXP");

        c.both("c(1+2i, -3i)", vec![z(1.0, 2.0), z(0.0, -3.0)]);
        c.both::<Vec<C>>("complex()", vec![]);
        c.refuses::<Vec<C>>("c(1i, NA)", "invalid value: NA is not allowed (element 2)");

        c.both("c(1+2i, NA_complex_)", vec![Some(z(1.0, 2.0)), None]);
        c.both::<Vec<Option<C>>>("complex()", vec![]);
        c.refuses::<Vec<Option<C>>>("1", "type mismatch: expected CPLXSXP, got REALSXP");
    });
}

#[cfg(feature = "ordered-float")]
#[test]
fn optional_ordered_floats() {
    use miniextendr_api::OrderedFloat;

    super::check(|c| {
        c.both("1.5", Some(OrderedFloat(1.5_f64)));
        c.both::<Option<OrderedFloat<f64>>>("NA_real_", None);
        c.reads::<Option<OrderedFloat<f64>>>("NULL", &None);
        c.refuses::<Option<OrderedFloat<f64>>>(
            "'a'",
            "type mismatch: expected REALSXP, got STRSXP",
        );

        c.both("c(1.5, NA)", vec![Some(OrderedFloat(1.5_f64)), None]);
        c.both::<Vec<Option<OrderedFloat<f64>>>>("double()", vec![]);
        c.refuses::<Vec<Option<OrderedFloat<f64>>>>(
            "'a'",
            "type mismatch: expected REALSXP, got STRSXP",
        );

        c.both("c(1.5, NA)", vec![Some(OrderedFloat(1.5_f32)), None]);
    });
}

#[cfg(feature = "tinyvec")]
#[test]
fn optional_tiny_vectors() {
    use miniextendr_api::{ArrayVec, TinyVec};

    super::check(|c| {
        type Tiny = TinyVec<[i32; 2]>;
        type Fixed = ArrayVec<[i32; 2]>;
        // The third element moves a TinyVec to the heap; NA is its bit pattern.
        c.both(
            "c(1L, NA, 3L)",
            Some(Tiny::from([1, i32::MIN, 3].as_slice())),
        );
        c.both("integer()", Some(Tiny::default()));
        c.both::<Option<Tiny>>("NULL", None);
        c.refuses::<Option<Tiny>>("'a'", "type mismatch: expected INTSXP, got STRSXP");

        c.both("c(1L, NA)", Some(Fixed::from([1, i32::MIN])));
        c.both("integer()", Some(Fixed::default()));
        c.both::<Option<Fixed>>("NULL", None);
        c.refuses::<Option<Fixed>>(
            "1:3",
            "invalid value: R vector length 3 exceeds ArrayVec capacity 2",
        );
    });
}

#[cfg(feature = "url")]
#[test]
fn urls() {
    use miniextendr_api::url_impl::Url;

    super::check(|c| {
        let url = |s: &str| Url::parse(s).unwrap();
        let invalid = "invalid value: invalid URL: relative URL without a base";
        c.both(
            "'https://example.org/a?b=c'",
            url("https://example.org/a?b=c"),
        );
        // The parsed URL is normalized on its way back.
        c.returns(url("HTTPS://Example.org"), "'https://example.org/'");
        c.refuses::<Url>("NA_character_", "unexpected NA value in STRSXP");
        c.refuses::<Url>("'a/b'", invalid);
        c.refuses::<Url>("1L", "type mismatch: expected STRSXP, got INTSXP");

        c.both("'https://example.org/'", Some(url("https://example.org/")));
        c.both::<Option<Url>>("NA_character_", None);
        c.reads::<Option<Url>>("NULL", &None);
        c.refuses::<Option<Url>>("'a/b'", invalid);

        c.both(
            "c('https://a.org/', 'https://b.org/')",
            vec![url("https://a.org/"), url("https://b.org/")],
        );
        c.both::<Vec<Url>>("character()", vec![]);
        c.refuses::<Vec<Url>>(
            "c('https://a.org/', NA)",
            "invalid value: NA is not allowed (element 2)",
        );

        c.both(
            "c('https://a.org/', NA)",
            vec![Some(url("https://a.org/")), None],
        );
        c.both::<Vec<Option<Url>>>("character()", vec![]);
        c.refuses::<Vec<Option<Url>>>("1L", "type mismatch: expected STRSXP, got INTSXP");
    });
}

/// TOML text comes in; the parsed value goes out as R data, so the two
/// directions are not inverses.
#[cfg(feature = "toml")]
#[test]
fn toml_values() {
    use miniextendr_api::toml_impl::{TomlValue, toml_from_str};

    super::check(|c| {
        let doc = |s: &str| toml_from_str(s).unwrap();
        c.reads("'a = 1'", &doc("a = 1"));
        c.reads("''", &doc(""));
        c.refuses::<TomlValue>(
            "NA_character_",
            "invalid value: NA not allowed for TOML parsing",
        );
        c.refuses::<TomlValue>(
            "c('', '')",
            "invalid value: expected character(1), got length 2",
        );
        c.refuses::<TomlValue>("1L", "type mismatch: expected STRSXP, got INTSXP");
        c.returns(
            doc("b = true\nf = 1.5\ni = 1\nbig = 3000000000\ns = 'x'\nxs = [1, 2]\nnone = []\nd = 2024-01-02\n[t]\nk = 'v'"),
            "list(b = TRUE, big = 3e9, d = '2024-01-02', f = 1.5, i = 1L, none = list(), \
             s = 'x', t = list(k = 'v'), xs = 1:2)",
        );

        c.reads("'a = 1'", &Some(doc("a = 1")));
        c.reads::<Option<TomlValue>>("NULL", &None);
        c.returns(Some(doc("a = 1")), "list(a = 1L)");
        c.returns(None::<TomlValue>, "NULL");

        c.reads("c('a = 1', '')", &vec![doc("a = 1"), doc("")]);
        c.reads::<Vec<TomlValue>>("character()", &vec![]);
        c.refuses::<Vec<TomlValue>>("c('', NA)", "invalid value: NA is not allowed (element 2)");
        c.returns(
            vec![doc("a = 1"), doc("a = 2")],
            "list(list(a = 1L), list(a = 2L))",
        );
        c.returns(Vec::<TomlValue>::new(), "list()");

        c.reads("c('a = 1', NA)", &vec![Some(doc("a = 1")), None]);
        c.reads::<Vec<Option<TomlValue>>>("character()", &vec![]);
        c.refuses::<Vec<Option<TomlValue>>>("1L", "type mismatch: expected STRSXP, got INTSXP");
        c.returns(vec![Some(doc("a = 1")), None], "list(list(a = 1L), NULL)");
    });
}

/// A `Table` only goes from Rust to R, as the text it renders to.
#[cfg(feature = "tabled")]
#[test]
fn rendered_tables() {
    use miniextendr_api::tabled_impl::{Builder, Style};

    super::check(|c| {
        let mut table = Builder::from_iter([["x", "y"], ["1", "\u{e9}"]]).build();
        table.with(Style::ascii());
        c.returns(
            table,
            r"'+---+---+\n| x | y |\n+---+---+\n| 1 | \u00e9 |\n+---+---+'",
        );
        c.returns(Builder::default().build(), "''");
    });
}

#[cfg(feature = "aho-corasick")]
#[test]
fn aho_corasick_refusals() {
    use miniextendr_api::aho_corasick_impl::AhoCorasick;

    super::check(|c| {
        c.refuses::<AhoCorasick>(
            "c('a', NA)",
            "invalid value: NA is not allowed as a pattern (element 2)",
        );
        c.refuses::<AhoCorasick>(
            "character()",
            "invalid value: aho-corasick requires at least one pattern",
        );
        c.refuses::<AhoCorasick>("1L", "type mismatch: expected STRSXP, got INTSXP");
    });
}

/// A `LevelFilter` is a choice: `NULL` selects the first one, a unique prefix
/// matches, and `NA` is refused.
#[cfg(feature = "log")]
#[test]
fn level_filters() {
    use miniextendr_api::optionals::log_impl::log::LevelFilter;

    super::check(|c| {
        for (name, level) in [
            ("off", LevelFilter::Off),
            ("error", LevelFilter::Error),
            ("warn", LevelFilter::Warn),
            ("info", LevelFilter::Info),
            ("debug", LevelFilter::Debug),
            ("trace", LevelFilter::Trace),
        ] {
            c.both(&format!("'{name}'"), level);
        }
        c.reads("'deb'", &LevelFilter::Debug);
        c.reads("NULL", &LevelFilter::Off);
        let choices = r#"expected one of "off", "error", "warn", "info", "debug", "trace""#;
        c.refuses::<LevelFilter>("'loud'", &format!("{choices}, got \"loud\""));
        c.refuses::<LevelFilter>("NA_character_", &format!("{choices}, got NA"));
        c.refuses::<LevelFilter>(
            "1L",
            &format!("{choices} (a string or factor), got integer"),
        );
    });
}

/// A missing date or time returns as `NA`, not `NaN`.
#[cfg(feature = "time")]
#[test]
fn missing_time_values() {
    use miniextendr_api::time_impl::{Date, OffsetDateTime};

    super::check(|c| {
        c.returns(None::<OffsetDateTime>, ".POSIXct(NA_real_, tz = 'UTC')");
        c.returns(
            vec![Some(OffsetDateTime::UNIX_EPOCH), None],
            ".POSIXct(c(0, NA), tz = 'UTC')",
        );
        c.returns(None::<Date>, "structure(NA_real_, class = 'Date')");
        c.returns(vec![None::<Date>], "structure(NA_real_, class = 'Date')");
    });
}

#[cfg(feature = "jiff")]
mod jiff {
    use miniextendr_api::jiff_impl::{SignedDuration, Timestamp, Zoned};

    const TYPE: &str = "type mismatch: expected REALSXP, got STRSXP";

    #[test]
    fn timestamps() {
        super::super::check(|c| {
            let at = |ms| Timestamp::from_millisecond(ms).unwrap();
            c.both(".POSIXct(1.5, tz = 'UTC')", at(1500));
            c.both(".POSIXct(-0.5, tz = 'UTC')", at(-500));
            // A Timestamp has no zone, so the source's is dropped.
            c.reads(".POSIXct(1.5, tz = 'Europe/Copenhagen')", &at(1500));
            c.refuses::<Timestamp>(".POSIXct(NA_real_)", "unexpected NA value in REALSXP");
            c.refuses::<Timestamp>("'a'", TYPE);

            c.both(".POSIXct(1.5, tz = 'UTC')", Some(at(1500)));
            c.reads::<Option<Timestamp>>(".POSIXct(NA_real_)", &None);
            c.reads::<Option<Timestamp>>("NULL", &None);
            c.returns(None::<Timestamp>, ".POSIXct(NA_real_, tz = 'UTC')");
            c.refuses::<Option<Timestamp>>("'a'", TYPE);

            c.both(".POSIXct(c(0, 1.5), tz = 'UTC')", vec![at(0), at(1500)]);
            c.both::<Vec<Timestamp>>(".POSIXct(double(), tz = 'UTC')", vec![]);
            c.refuses::<Vec<Timestamp>>(
                ".POSIXct(c(0, NA))",
                "invalid value: NA is not allowed (element 2)",
            );

            c.reads(".POSIXct(c(0, NA))", &vec![Some(at(0)), None]);
            c.returns(vec![Some(at(0)), None], ".POSIXct(c(0, NA), tz = 'UTC')");
            c.both::<Vec<Option<Timestamp>>>(".POSIXct(double(), tz = 'UTC')", vec![]);
            c.refuses::<Vec<Option<Timestamp>>>("'a'", TYPE);
        });
    }

    #[test]
    fn zoned_times() {
        super::super::check(|c| {
            let at = |ms| {
                Timestamp::from_millisecond(ms)
                    .unwrap()
                    .in_tz("Europe/Copenhagen")
                    .unwrap()
            };
            c.both(".POSIXct(1.5, tz = 'Europe/Copenhagen')", at(1500));
            c.refuses::<Zoned>(
                ".POSIXct(NA_real_, tz = 'UTC')",
                "unexpected NA value in REALSXP",
            );
            c.refuses::<Zoned>(".POSIXct(0, tz = 'Mars/Base')", "invalid value: unknown IANA tz \"Mars/Base\": failed to find time zone `Mars/Base` in time zone database");
            c.refuses::<Zoned>("'a'", TYPE);

            c.both(".POSIXct(1.5, tz = 'Europe/Copenhagen')", Some(at(1500)));
            c.reads::<Option<Zoned>>(".POSIXct(NA_real_, tz = 'UTC')", &None);
            c.reads::<Option<Zoned>>("NULL", &None);
            c.returns(None::<Zoned>, ".POSIXct(NA_real_, tz = 'UTC')");

            c.both(
                ".POSIXct(c(0, 1.5), tz = 'Europe/Copenhagen')",
                vec![at(0), at(1500)],
            );
            c.both::<Vec<Zoned>>(".POSIXct(double(), tz = 'UTC')", vec![]);
            c.refuses::<Vec<Zoned>>(
                ".POSIXct(c(0, NA), tz = 'UTC')",
                "invalid value: NA is not allowed (element 2)",
            );

            c.reads(
                ".POSIXct(c(0, NA), tz = 'Europe/Copenhagen')",
                &vec![Some(at(0)), None],
            );
            c.returns(
                vec![Some(at(0)), None],
                ".POSIXct(c(0, NA), tz = 'Europe/Copenhagen')",
            );
            c.both::<Vec<Option<Zoned>>>(".POSIXct(double(), tz = 'UTC')", vec![]);
        });
    }

    #[test]
    fn signed_durations() {
        super::super::check(|c| {
            let of = SignedDuration::from_millis;
            c.both("as.difftime(-1.5, units = 'secs')", of(-1500));
            c.refuses::<SignedDuration>(
                "as.difftime(NA_real_, units = 'secs')",
                "unexpected NA value in REALSXP",
            );
            c.refuses::<SignedDuration>("'a'", TYPE);

            c.both("as.difftime(1.5, units = 'secs')", Some(of(1500)));
            c.reads::<Option<SignedDuration>>("as.difftime(NA_real_, units = 'secs')", &None);
            c.reads::<Option<SignedDuration>>("NULL", &None);
            c.returns(
                None::<SignedDuration>,
                "as.difftime(NA_real_, units = 'secs')",
            );

            c.both(
                "as.difftime(c(0, 1.5), units = 'secs')",
                vec![of(0), of(1500)],
            );
            c.both::<Vec<SignedDuration>>("as.difftime(double(), units = 'secs')", vec![]);
            c.refuses::<Vec<SignedDuration>>(
                "as.difftime(c(0, NA), units = 'secs')",
                "invalid value: NA is not allowed (element 2)",
            );

            c.reads(
                "as.difftime(c(0, NA), units = 'secs')",
                &vec![Some(of(0)), None],
            );
            c.returns(
                vec![Some(of(0)), None],
                "as.difftime(c(0, NA), units = 'secs')",
            );
            c.both::<Vec<Option<SignedDuration>>>("as.difftime(double(), units = 'secs')", vec![]);

            for (unit, seconds) in [
                ("secs", 1),
                ("mins", 60),
                ("hours", 3_600),
                ("days", 86_400),
                ("weeks", 604_800),
            ] {
                let half = of(1500 * seconds);
                let scalar = format!("as.difftime(1.5, units = '{unit}')");
                c.reads(&scalar, &half);
                c.reads(&scalar, &Some(half));
                c.reads(
                    &format!("as.difftime(c(-1.5, 0), units = '{unit}')"),
                    &vec![-half, of(0)],
                );
                let missing = format!("as.difftime(c(1.5, NA), units = '{unit}')");
                c.reads(&missing, &vec![Some(half), None]);
                c.refuses::<Vec<SignedDuration>>(
                    &missing,
                    "invalid value: NA is not allowed (element 2)",
                );
                let missing = format!("as.difftime(NA_real_, units = '{unit}')");
                c.reads(&missing, &None::<SignedDuration>);
                c.refuses::<SignedDuration>(&missing, "unexpected NA value in REALSXP");
            }

            // Products that are not whole nanoseconds in binary.
            c.reads("as.difftime(1.9, units = 'secs')", &of(1900));
            c.reads("as.difftime(0.29, units = 'mins')", &of(17_400));
            c.reads("as.difftime(0.1, units = 'hours')", &of(360_000));
            c.reads("as.difftime(-0.07, units = 'days')", &of(-6_048_000));

            c.reads("1.5", &of(1500));
            c.reads("1.5", &Some(of(1500)));
            c.reads("c(1.5, 2)", &vec![of(1500), of(2000)]);
            c.reads("c(1.5, NA)", &vec![Some(of(1500)), None]);

            for (units, got) in [
                ("'fortnights'", "\"fortnights\""),
                ("'min'", "\"min\""),
                ("NA_character_", "NA"),
                ("60L", "of type integer and length 1"),
                ("c('secs', 'mins')", "of type character and length 2"),
                ("character()", "of type character and length 0"),
            ] {
                let message = format!(
                    "invalid value: difftime has units {got}, \
                     expected \"secs\", \"mins\", \"hours\", \"days\" or \"weeks\""
                );
                let src = format!("structure(5, class = 'difftime', units = {units})");
                c.refuses::<SignedDuration>(&src, &message);
                c.refuses::<Option<SignedDuration>>(&src, &message);
                c.refuses::<Vec<SignedDuration>>(&src, &message);
                c.refuses::<Vec<Option<SignedDuration>>>(&src, &message);
            }

            // In range as seconds, out of range as weeks.
            let src = "as.difftime(2^50, units = 'weeks')";
            let reason = "difftime is outside the range of jiff::SignedDuration: \
                          680944263658419000000 seconds";
            let message = format!("invalid value: {reason}");
            c.refuses::<SignedDuration>(src, &message);
            c.refuses::<Option<SignedDuration>>(src, &message);
            let message = format!("{message} (element 1)");
            c.refuses::<Vec<SignedDuration>>(src, &message);
            c.refuses::<Vec<Option<SignedDuration>>>(src, &message);
        });
    }
}
