use super::*;

/// Stringify the derive output (whitespace-normalised) for substring assertions.
fn expand(input: DeriveInput) -> String {
    derive_dataframe_row(input).unwrap().to_string()
}

#[test]
fn known_column_names_have_one_table_even_among_dynamic_columns() {
    let fixed = expand(syn::parse_quote! {
        #[dataframe(tag = "kind")]
        enum Event {
            Start { id: i32, #[dataframe(as_factor)] direction: Direction },
            Stop,
        }
    });
    let expanded = expand(syn::parse_quote! {
        struct Row {
            id: i32,
            #[dataframe(expand)]
            values: Vec<f64>,
            label: String,
        }
    });
    for code in [&fixed, &expanded] {
        assert!(code.contains("set_data_frame_class"));
        assert!(!code.contains("from_raw_pairs"));
        assert!(!code.contains("set_class_str"));
    }
    assert!(fixed.contains(r#"StaticStrings :: new (& ["kind" , "id" , "direction"])"#));
    assert!(!fixed.contains("ListAccumulator"));
    assert!(expanded.contains(r#"StaticStrings :: new (& ["id" , "label"])"#));
    assert!(expanded.contains("push_static"));
    assert!(expanded.contains("push_named"));
}

#[test]
fn struct_as_factor_is_one_readable_column() {
    let input: DeriveInput = syn::parse_quote! {
        struct Row {
            #[dataframe(as_factor, rename = "direction")]
            dir: Direction,
        }
    };
    let syn::Data::Struct(data) = &input.data else {
        unreachable!()
    };
    let resolved = resolve_struct_field(
        data.fields.iter().next().unwrap(),
        0,
        false,
        &mut NanColumns::default(),
    )
    .unwrap()
    .unwrap();
    assert!(matches!(&resolved, ResolvedField::Single(_)));
    assert!(field_reader_capable(&resolved));
    let code = expand(input);
    assert!(code.contains("write_factor_column"));
    assert!(code.contains("read_factor_column"));
    assert!(code.contains("push_factor_field"));
    assert!(code.contains("fn rows_from_dataframe ("));
    assert!(!code.contains("RowRead :: Parallel"));
}

/// `Option<T>` uses the nullable `UnitEnumFactor` methods in both directions (#2133).
#[test]
fn struct_as_factor_option_is_an_na_able_readable_column() {
    let input: DeriveInput = syn::parse_quote! {
        struct Row {
            #[dataframe(as_factor)]
            dir: Option<Direction>,
        }
    };
    let syn::Data::Struct(data) = &input.data else {
        unreachable!()
    };
    let resolved = resolve_struct_field(
        data.fields.iter().next().unwrap(),
        0,
        false,
        &mut NanColumns::default(),
    )
    .unwrap()
    .unwrap();
    assert!(field_reader_capable(&resolved));
    let code = expand(input);
    assert!(
        code.contains("UnitEnumFactor > :: write_optional_factor_column"),
        "{code}"
    );
    assert!(
        code.contains("UnitEnumFactor > :: read_optional_factor_column (__col_sexp)"),
        "{code}"
    );
    assert!(
        !code.contains("< Option < Direction > as :: miniextendr_api :: factor :: UnitEnumFactor"),
        "{code}"
    );
}

/// An enum variant field keeps refusing `Option<T>` under `as_factor`, with
/// a message about the field rather than the generic `Option` advice.
#[test]
fn enum_as_factor_option_is_refused_at_the_field() {
    let input = syn::parse_quote! {
        #[dataframe(tag = "kind")]
        enum Event {
            Move {
                #[dataframe(as_factor)]
                dir: Option<Direction>,
            },
            Stop,
        }
    };
    let error = derive_dataframe_row(input).unwrap_err().to_string();
    assert!(error.contains("not `Option<T>`"), "{error}");
    assert!(!error.contains("as_list"), "{error}");
}

#[test]
fn struct_as_factor_rejects_non_enum_shapes_at_the_field() {
    for ty in [quote! { i32 }, quote! { Vec<i32> }, quote! { [i32; 2] }] {
        let input = syn::parse_quote! {
            struct Row { #[dataframe(as_factor)] value: #ty }
        };
        let error = derive_dataframe_row(input).unwrap_err().to_string();
        assert!(error.contains("`as_factor` is only valid"), "{error}");
    }
}

#[test]
fn enum_columns_compare_standard_spellings_without_string_coercion() {
    let string_ty = syn::parse_quote!(String);
    // A `macro_rules!` `$t:ty` reaches the derive in an invisible group.
    let from_macro = proc_macro2::Group::new(proc_macro2::Delimiter::None, quote!(i32));
    for (first, second) in [
        (quote!(#from_macro), quote!(i32)),
        (quote!((i32)), quote!(::core::primitive::i32)),
        (quote!(&'a str), quote!(&'a ::core::primitive::str)),
        (quote!(i32), quote!(::core::primitive::i32)),
        (quote!(std::primitive::i32), quote!(i32)),
        (quote!(String), quote!(std::string::String)),
        (
            quote!(::alloc::string::String),
            quote!(::std::string::String),
        ),
        (
            quote!(Vec<i32>),
            quote!(::std::vec::Vec<::core::primitive::i32>),
        ),
        (
            quote!(Box<[i32]>),
            quote!(::alloc::boxed::Box<[std::primitive::i32]>),
        ),
        (quote!(&[i32]), quote!(&[::core::primitive::i32])),
        (
            quote!(Option<String>),
            quote!(::core::option::Option<::alloc::string::String>),
        ),
        // A datetime crate path matches itself behind `::` or the
        // `miniextendr_api` re-export.
        (quote!(jiff::Timestamp), quote!(::jiff::Timestamp)),
        (
            quote!(miniextendr_api::jiff::civil::Date),
            quote!(jiff::civil::Date),
        ),
        (quote!(::miniextendr_api::time::Date), quote!(time::Date)),
    ] {
        let first: syn::Type = syn::parse2(first).unwrap();
        let second: syn::Type = syn::parse2(second).unwrap();
        for coerce in [false, true] {
            let mut registry = ColumnRegistry::new(coerce, &string_ty);
            registry
                .register(
                    "value",
                    &first,
                    ColumnKind::Value,
                    0,
                    &syn::parse_quote!(A),
                    proc_macro2::Span::call_site(),
                )
                .unwrap();
            registry
                .register(
                    "value",
                    &second,
                    ColumnKind::Value,
                    1,
                    &syn::parse_quote!(B),
                    proc_macro2::Span::call_site(),
                )
                .unwrap();
            assert_eq!(registry.columns[0].ty, first);
            assert!(!registry.columns[0].string_coerced);
            assert_eq!(registry.columns[0].present_in, [0, 1]);
        }
    }
}

/// Without `conflicts`, a column takes every same-named field and keeps the
/// first spelling, whatever the others write: rustc decides whether they are
/// one type (#2141). Under `conflicts = "string"`, spellings that differ make a
/// `String` column, real conflicts and spellings the derive can't resolve alike.
#[test]
fn enum_columns_merge_and_string_mode_still_compares_spellings() {
    let string_ty = syn::parse_quote!(String);
    for (first, second) in [
        (quote!(f64), quote!(String)),
        (quote!(Vec<i32>), quote!(Vec<f64>)),
        (quote!(Box<[i32]>), quote!(Vec<i32>)),
        (quote!(custom::String), quote!(std::string::String)),
        (quote!(left::Value), quote!(right::Value)),
        // Not a prelude name: a bare `HashMap` is whatever the user imported.
        (
            quote!(HashMap<String, i32>),
            quote!(std::collections::HashMap<String, i32>),
        ),
        // Aliases and module-relative paths are compared as written.
        (quote!(primitive::i32), quote!(i32)),
        (quote!(Id), quote!(i32)),
        (
            quote!(std::cmp::Ordering),
            quote!(std::sync::atomic::Ordering),
        ),
        // Two datetime types, and a bare name the derive can't resolve.
        (quote!(jiff::civil::Date), quote!(time::Date)),
        (quote!(Timestamp), quote!(jiff::Timestamp)),
    ] {
        let first: syn::Type = syn::parse2(first).unwrap();
        let second: syn::Type = syn::parse2(second).unwrap();
        let mut registry = ColumnRegistry::new(false, &string_ty);
        registry
            .register(
                "value",
                &first,
                ColumnKind::Value,
                0,
                &syn::parse_quote!(A),
                proc_macro2::Span::call_site(),
            )
            .unwrap();
        registry
            .register(
                "value",
                &second,
                ColumnKind::Value,
                1,
                &syn::parse_quote!(B),
                proc_macro2::Span::call_site(),
            )
            .unwrap();
        assert_eq!(registry.columns[0].ty, first);
        assert!(!registry.columns[0].string_coerced);
        assert_eq!(registry.columns[0].present_in, [0, 1]);

        let mut registry = ColumnRegistry::new(true, &string_ty);
        registry
            .register(
                "value",
                &first,
                ColumnKind::Value,
                0,
                &syn::parse_quote!(A),
                proc_macro2::Span::call_site(),
            )
            .unwrap();
        registry
            .register(
                "value",
                &second,
                ColumnKind::Value,
                1,
                &syn::parse_quote!(B),
                proc_macro2::Span::call_site(),
            )
            .unwrap();
        assert!(registry.columns[0].string_coerced);
        assert_eq!(registry.columns[0].ty, string_ty);
    }
}

/// Every field reaches its column through `SameColumn`, spanned at the field,
/// in every fill and in the reader, so a field spelled otherwise than its
/// column is checked by rustc (#2141).
#[test]
fn enum_fields_spelled_otherwise_join_their_column_through_same_column() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        #[dataframe(tag = "kind")]
        enum Row {
            A { id: i32, at: Inner },
            B { id: ::ids::Id, at: Located },
        }
    });
    // Every field joins its column, the first variant's own included (the
    // identity impl), so rustc checks each field against the column's type.
    for (method, field, column) in [
        ("into_column", ":: ids :: Id", "i32"),
        ("column_ref", ":: ids :: Id", "i32"),
        ("into_column", "i32", "i32"),
        ("into_column", "Located", "Inner"),
    ] {
        let call = format!(
            "< {field} as :: miniextendr_api :: dataframe :: SameColumn < {column} >> :: {method}"
        );
        assert!(code.contains(&call), "missing `{call}` in:\n{code}");
    }
}

/// Expanded, map and auto-expand fields join their columns the same way:
/// each element (or the map's key and value vectors, or the auto-expand
/// container) goes through `SameColumn` in the fills and the reader (#2141).
#[test]
fn enum_expanded_fields_join_their_columns_through_same_column() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        #[dataframe(tag = "kind")]
        enum Row {
            A {
                pair: [i32; 2],
                #[dataframe(width = 2)]
                some: Vec<f64>,
                tags: ::std::collections::HashMap<String, i32>,
                #[dataframe(expand)]
                values: Vec<i32>,
            },
            B {
                pair: [Id; 2],
                #[dataframe(width = 2)]
                some: Vec<Real>,
                tags: ::std::collections::HashMap<Text, Id>,
                #[dataframe(expand)]
                values: Vec<Id>,
            },
        }
    });
    for call in [
        "< Id as :: miniextendr_api :: dataframe :: SameColumn < i32 >> :: into_column",
        "< Real as :: miniextendr_api :: dataframe :: SameColumn < f64 >> :: into_column",
        "< :: std :: vec :: Vec < Text > as :: miniextendr_api :: dataframe :: SameColumn < :: std :: vec :: Vec < String > >> :: into_column",
        "< :: std :: vec :: Vec < Id > as :: miniextendr_api :: dataframe :: SameColumn < :: std :: vec :: Vec < i32 > >> :: into_column",
        "< Vec < Id > as :: miniextendr_api :: dataframe :: SameColumn < Vec < i32 > >> :: into_column",
        "< Vec < Id > as :: miniextendr_api :: dataframe :: SameColumn < Vec < i32 > >> :: column_ref",
    ] {
        assert!(code.contains(call), "missing `{call}` in:\n{code}");
    }

    // The reader takes each element back out of its column the same way.
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        #[dataframe(tag = "kind")]
        enum Row {
            A { pair: [i32; 2], at: Inner },
            B { pair: [primitive::i32; 2], at: Located },
        }
    });
    for call in [
        "< primitive :: i32 as :: miniextendr_api :: dataframe :: SameColumn < i32 >> :: from_column",
        "< i32 as :: miniextendr_api :: dataframe :: SameColumn < i32 >> :: from_column",
        "< Located as :: miniextendr_api :: dataframe :: SameColumn < Inner >> :: from_column",
    ] {
        assert!(code.contains(call), "missing `{call}` in:\n{code}");
    }
}

/// Same-named fields of different kinds (a value, an `as_factor` value, a
/// nested struct) can't share a column, whatever their types.
#[test]
fn enum_columns_refuse_fields_of_another_kind() {
    let input: DeriveInput = syn::parse_quote! {
        enum Row {
            A { id: i32 },
            B { id: Id },
        }
    };
    let error = derive_dataframe_row(input).unwrap_err().to_string();
    assert!(
        error.contains(
            "field `id` is a nested struct (a bare type name other than a primitive or `String` \
             is flattened as one) in variant `B` but a value column in variant `A`"
        ),
        "{error}"
    );

    let input: DeriveInput = syn::parse_quote! {
        enum Row {
            A { #[dataframe(as_factor)] level: Level },
            B { level: Level },
        }
    };
    let error = derive_dataframe_row(input).unwrap_err().to_string();
    assert!(
        error.contains("field `level` is a nested struct"),
        "{error}"
    );
    assert!(
        error.contains("but an `as_factor` column in variant `A`"),
        "{error}"
    );
}

/// Auto-expanded fields keep one container kind; element conflicts can become text.
#[test]
fn enum_auto_expand_elements_merge_with_optional_string_coercion() {
    let input: DeriveInput = syn::parse_quote! {
        enum Row {
            A { #[dataframe(expand)] values: Vec<i32> },
            B { #[dataframe(expand)] values: Vec<Id> },
        }
    };
    derive_dataframe_row(input).unwrap();

    let input: DeriveInput = syn::parse_quote! {
        #[dataframe(conflicts = "string")]
        enum Row {
            A { #[dataframe(expand)] values: Vec<i32> },
            B { #[dataframe(expand)] values: Vec<f64> },
        }
    };
    derive_dataframe_row(input).unwrap();

    let input: DeriveInput = syn::parse_quote! {
        enum Row {
            A { #[dataframe(expand)] values: Vec<i32> },
            B { #[dataframe(expand)] values: Box<[i32]> },
        }
    };
    let error = derive_dataframe_row(input).unwrap_err().to_string();
    assert!(error.contains("container type mismatch"), "{error}");
}

#[test]
fn string_conflicts_name_incompatible_list_and_flattened_columns() {
    for (input, message) in [
        (
            syn::parse_quote! {
                #[dataframe(conflicts = "string")]
                enum Row { A { v: BTreeMap<String, i32> }, B { v: BTreeMap<String, f64> } }
            },
            "list column 'v_values'",
        ),
        (
            syn::parse_quote! {
                #[dataframe(conflicts = "string")]
                enum Row { A { v: HashMap<i32, String> }, B { v: HashMap<String, String> } }
            },
            "list column 'v_keys'",
        ),
        (
            syn::parse_quote! {
                #[dataframe(conflicts = "string")]
                enum Row { A { v: Position }, B { v: Velocity } }
            },
            "nested struct column 'v'",
        ),
    ] {
        let error = derive_dataframe_row(input).unwrap_err().to_string();
        assert!(error.contains(message), "{error}");
        assert!(error.contains("variants 'A' and 'B'"), "{error}");
        assert!(error.contains("rename"), "{error}");
    }
}

/// `Option<scalar>` struct fields are a single NA-able column (#1437): the
/// derive accepts them, keeps the full `Option<T>` as the companion element
/// type, and still emits the readers (the reader gate already knew the shape).
#[test]
fn option_scalar_struct_field_is_single_nullable_column() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        struct Obs {
            id: i32,
            weight: Option<f64>,
            label: Option<String>,
            flag: Option<bool>,
        }
    });
    assert!(code.contains("weight"), "column kept, got:\n{code}");
    assert!(
        code.contains("Option < f64 >"),
        "companion stores Option<f64>, got:\n{code}"
    );
    assert!(code.contains("fn rows_from_dataframe ("));
    assert!(code.contains("RowRead :: Parallel"));
}

#[test]
fn nullable_raw_columns_explain_the_missing_na_representation() {
    for ty in [
        quote! { Option<u8> },
        quote! { ::core::option::Option<::core::primitive::u8> },
        quote! { std::option::Option<std::primitive::u8> },
    ] {
        let input = syn::parse_quote! { struct Row { bytes: #ty } };
        let error = derive_dataframe_row(input).unwrap_err().to_string();
        assert!(error.contains("raw vectors have no NA value"), "{error}");
        assert!(error.contains("Option<u16>"), "{error}");
        assert!(error.contains("Option<i32>"), "{error}");
    }
    for ty in [
        quote! { u8 },
        quote! { Option<u16> },
        quote! { Option<i32> },
    ] {
        let input = syn::parse_quote! { struct Row { bytes: #ty } };
        assert!(derive_dataframe_row(input).is_ok());
    }
}

/// Every shape that pads a `u8` column with NA is rejected at the field;
/// shapes that never need NA cells still derive (#2025).
#[test]
fn padded_raw_columns_name_the_field() {
    for field in [
        quote! { #[dataframe(width = 2)] bytes: Vec<u8> },
        quote! { #[dataframe(expand)] bytes: Vec<u8> },
        quote! { #[dataframe(expand)] bytes: Box<[::core::primitive::u8]> },
    ] {
        let input = syn::parse_quote! { struct Row { #field } };
        let error = derive_dataframe_row(input).unwrap_err().to_string();
        assert!(error.contains("pads shorter rows with NA"), "{error}");
        assert!(error.contains("raw vectors have no NA value"), "{error}");
    }
    for variant in [
        quote! { Bytes { byte: u8 } },
        quote! { Bytes(::core::primitive::u8) },
        quote! { Bytes { byte: Option<u8> } },
        quote! { Bytes([u8; 2]) },
        quote! { Bytes { #[dataframe(width = 2)] bytes: Vec<u8> } },
        quote! { Bytes(#[dataframe(expand)] Vec<u8>) },
    ] {
        let input = syn::parse_quote! {
            #[dataframe(tag = "kind")]
            enum Row { #variant, Empty }
        };
        let error = derive_dataframe_row(input).unwrap_err().to_string();
        assert!(
            error.contains("NA in rows of the other variants"),
            "{error}"
        );
        assert!(!error.contains("Use `u8`"), "{error}");
    }
    for input in [
        syn::parse_quote! { struct Row { byte: u8, pair: [u8; 2], bytes: Vec<u8> } },
        syn::parse_quote! {
            #[dataframe(tag = "kind")]
            enum Row { Bytes { bytes: Vec<u8> }, Empty }
        },
    ] {
        assert!(derive_dataframe_row(input).is_ok());
    }
}

#[test]
fn optional_struct_uses_the_inner_schema_and_nullable_companion() {
    let code = expand(syn::parse_quote! {
        struct Row {
            #[dataframe(flatten)]
            payload: ::std::option::Option<geom::Point>,
        }
    });
    assert!(code.contains("Option < geom :: Point >"));
    assert!(code.contains(
        "< geom :: Point as :: miniextendr_api :: dataframe :: DataFrameRow > :: COLUMNS"
    ));
    assert!(code.contains("append_frame_columns"));
    assert!(code.contains("__present_idx"));
    assert!(code.contains("read_optional_rows"));
    assert!(code.contains("fn rows_from_dataframe ("));
    assert!(!code.contains("RowRead :: Parallel"));
}

/// #484: map and collection wrappers still need an explicit list-column.
#[test]
fn unsupported_optional_struct_fields_still_rejected() {
    for field_ty in [
        quote::quote!(Option<HashMap<String, i32>>),
        quote::quote!(Option<Option<i32>>),
        quote::quote!(Option<Vec<f64>>),
    ] {
        let input: DeriveInput = syn::parse_quote! {
            #[derive(DataFrameRow)]
            struct Row {
                id: i32,
                payload: #field_ty,
            }
        };
        let err = derive_dataframe_row(input)
            .expect_err("unsupported Option wrapper must be rejected")
            .to_string();
        assert!(
            err.contains("does not support `Option<…>`")
                && err.contains("supported only around a scalar")
                && err.contains("`Option<jiff::Timestamp>`")
                && err.contains("nested DataFrameRow"),
            "message must name the supported shape, got: {err}"
        );
    }
}

#[test]
fn nan_conversion_only_visits_selected_real_columns() {
    let ordinary = expand(syn::parse_quote! { struct Raw { value: f64 } });
    assert!(!ordinary.contains("is_nan"));
    let other = expand(syn::parse_quote! {
        #[dataframe(nan_as_na)]
        struct Other { id: i32, values: Vec<f64> }
    });
    assert!(!other.contains("is_nan"));
    let tuple = expand(syn::parse_quote! {
        #[dataframe(nan_as_na)]
        enum Reading { Single(::core::primitive::f64), Pair([f64; 2]) }
    });
    assert!(tuple.contains("is_nan"));
    assert!(tuple.contains("NA_REAL"));
}

#[test]
fn nan_conversion_tracks_renamed_and_expanded_columns() {
    let fields: syn::FieldsNamed = syn::parse_quote! {{
        #[dataframe(nan_as_na, rename = "xy")]
        pair: &'a [f64; 2],
        #[dataframe(nan_as_na, width = 2)]
        fixed: Box<[f64]>,
        #[dataframe(nan_as_na, expand)]
        line: &'a [f64],
    }};
    let mut cols = NanColumns::default();
    for (i, field) in fields.named.iter().enumerate() {
        resolve_struct_field(field, i, false, &mut cols).unwrap();
    }
    assert_eq!(
        cols.named,
        ["xy_1", "xy_2", "fixed_1", "fixed_2", "line"]
            .into_iter()
            .map(String::from)
            .collect()
    );
}

/// A datetime type spelled by its crate path is one column, `Option<T>` an
/// NA-able one, both read back; each field asserts the feature marker.
#[test]
fn datetime_crate_paths_are_readable_columns() {
    let input: DeriveInput = syn::parse_quote! {
        struct Obs {
            at: jiff::Timestamp,
            seen: Option<::jiff::Timestamp>,
            zoned: miniextendr_api::jiff::Zoned,
            lag: jiff::SignedDuration,
            day: Option<jiff::civil::Date>,
            stamp: time::OffsetDateTime,
            due: Option<::miniextendr_api::time::Date>,
            wait: time::Duration,
            took: std::time::Duration,
            left: Option<::core::time::Duration>,
        }
    };
    let syn::Data::Struct(data) = &input.data else {
        unreachable!()
    };
    for (i, field) in data.fields.iter().enumerate() {
        let resolved = resolve_struct_field(field, i, false, &mut NanColumns::default())
            .unwrap()
            .unwrap();
        assert!(matches!(&resolved, ResolvedField::Single(_)), "field {i}");
        assert!(field_reader_capable(&resolved), "field {i}");
    }
    let code = expand(input);
    assert_eq!(code.matches("DataFrameDateTime").count(), 10, "{code}");
    assert!(code.contains("_assert_datetime_column :: < jiff :: Timestamp >"));
    assert!(code.contains("_assert_datetime_column :: < :: jiff :: Timestamp >"));
    assert!(code.contains("fn rows_from_dataframe ("));
    assert!(code.contains("RowRead :: Parallel"));
}

#[test]
fn datetime_containers_have_readers_and_feature_checks() {
    let code = expand(syn::parse_quote! {
        struct Row {
            stamps: Vec<jiff::Timestamp>,
            maybe: Option<Vec<jiff::Zoned>>,
            days: [time::Date; 2],
            #[dataframe(width = 2)]
            first: Vec<time::OffsetDateTime>,
            #[dataframe(expand)]
            delays: Vec<jiff::SignedDuration>,
            dates: BTreeMap<String, jiff::civil::Date>,
            by_id: HashMap<i32, time::Date>,
        }
    });
    assert!(code.contains("fn rows_from_dataframe ("), "{code}");
    assert_eq!(code.matches("DataFrameDateTime").count(), 7, "{code}");
    let tagged = expand(syn::parse_quote! {
        #[dataframe(tag = "kind")]
        enum Event { One(Vec<time::Date>), Two { by_id: HashMap<i32, jiff::Timestamp> } }
    });
    assert!(tagged.contains("fn rows_from_dataframe ("), "{tagged}");
    assert_eq!(tagged.matches("DataFrameDateTime").count(), 2, "{tagged}");
}

#[test]
fn explicit_datetime_uses_readers_for_imported_names() {
    for input in [
        syn::parse_quote! { struct Row { #[dataframe(datetime)] at: Option<Timestamp> } },
        syn::parse_quote! {
            #[dataframe(tag = "kind")]
            enum Event {
                One { #[dataframe(datetime)] at: Timestamp },
                Two { at: jiff::Timestamp },
                Three(#[dataframe(datetime, rename = "at")] Timestamp),
            }
        },
    ] {
        let code = expand(input);
        assert!(code.contains("fn rows_from_dataframe ("), "{code}");
        assert!(
            !code.contains("< Timestamp as :: miniextendr_api :: dataframe :: DataFrameRow >"),
            "{code}"
        );
    }
    for attr in [
        quote!(as_list),
        quote!(as_factor),
        quote!(width = 2),
        quote!(expand),
    ] {
        let input =
            syn::parse_quote! { struct Row { #[dataframe(datetime, #attr)] at: Timestamp } };
        assert!(
            derive_dataframe_row(input)
                .unwrap_err()
                .to_string()
                .contains("`datetime` cannot")
        );
    }
}

/// Only crate paths are datetime columns: a bare or module-relative name may
/// be the user's own struct and still flattens, and types without column
/// conversions are not recognized. An optional bare name also selects
/// the nested row path unless the field opts into `datetime`.
#[test]
fn datetime_bare_names_keep_their_meaning() {
    for ty in [
        quote!(Timestamp),
        quote!(Date),
        quote!(civil::Date),
        quote!(crate::time::Date),
        quote!(self::jiff::Timestamp),
        quote!(jiff::Span),
        quote!(jiff::civil::DateTime),
        quote!(Duration),
        quote!(time::Time),
        quote!(std::time::Instant),
    ] {
        let ty: syn::Type = syn::parse2(ty).unwrap();
        assert!(
            matches!(classify_field_type(&ty), Ok(FieldTypeKind::Struct { .. })),
            "{}",
            quote!(#ty)
        );
    }
    let code = expand(syn::parse_quote! {
        struct Row { at: Option<Timestamp> }
    });
    assert!(
        code.contains(
            "< Timestamp as :: miniextendr_api :: dataframe :: DataFrameRow > :: COLUMNS"
        )
    );
    assert!(code.contains("read_optional_rows"));
    assert!(!code.contains("DataFrameDateTime"));
}

/// An enum variant's datetime field is one `Vec<Option<T>>` column shared
/// with another variant's spelling of the same path, and reads back;
/// `Option<T>` there is rejected like any `Option<scalar>`.
#[test]
fn datetime_enum_variant_fields() {
    let code = expand(syn::parse_quote! {
        #[dataframe(tag = "kind")]
        enum Event {
            Start { at: jiff::Timestamp },
            Stop { at: ::jiff::Timestamp, day: time::Date },
        }
    });
    assert_eq!(code.matches("DataFrameDateTime").count(), 3, "{code}");
    assert!(code.contains("fn rows_from_dataframe ("), "{code}");

    let input: DeriveInput = syn::parse_quote! {
        #[dataframe(tag = "kind")]
        enum Event {
            Start { at: Option<jiff::Timestamp> },
            Stop { code: i32 },
        }
    };
    let error = derive_dataframe_row(input).unwrap_err().to_string();
    assert!(
        error.contains("already become `Option<T>` columns"),
        "{error}"
    );
}

/// Enum variant fields already become `Option<T>` columns (absent for the
/// other variants), so an `Option<scalar>` field there is rejected with a
/// pointer to the bare scalar instead of failing on `Vec<Option<Option<T>>>`.
/// A qualified payload gets the same message, not the generic wrapper one.
#[test]
fn option_scalar_enum_variant_field_rejected() {
    for note_ty in [
        quote::quote!(Option<String>),
        quote::quote!(::core::option::Option<::std::string::String>),
    ] {
        let input: DeriveInput = syn::parse_quote! {
            #[derive(DataFrameRow)]
            #[dataframe(tag = "kind")]
            enum Event {
                Click { x: f64, note: #note_ty },
                Key { code: i32 },
            }
        };
        let err = derive_dataframe_row(input)
            .expect_err("Option<scalar> in enum variant must be rejected")
            .to_string();
        assert!(
            err.contains("already become `Option<T>` columns"),
            "got: {err}"
        );
    }
}

#[test]
fn remote_rows_collect_without_an_owned_constructor() {
    for input in [
        syn::parse_quote! { #[dataframe(remote = "other::Point")] struct Point { id: i32 } },
        syn::parse_quote! { #[dataframe(remote = "other::Event", tag = "kind")] enum Event { Id(i32), Empty } },
    ] {
        let code = expand(input);
        assert!(code.contains("FromIterator < other ::"), "{code}");
        assert!(!code.contains("fn from_remote ("), "{code}");
        assert!(code.contains("fn from_remote_ref ("), "{code}");
    }
}

#[test]
fn readers_borrow_the_frame_without_inherent_sexp_methods() {
    for input in [
        syn::parse_quote! { struct Row { id: i32 } },
        syn::parse_quote! { #[dataframe(tag = "kind")] enum Row { Value { id: i32 }, Empty } },
    ] {
        let code = expand(input);
        assert!(code.contains("fn rows_from_dataframe ("), "{code}");
        assert!(code.contains("RowRead :: Parallel"), "{code}");
        assert!(!code.contains("fn try_from_dataframe"), "{code}");
        assert!(!code.contains("DataFrame :: from_sexp"), "{code}");
    }
}

/// A qualified scalar classifies like its bare name (#2036): a leading `::`
/// or a path prefix keeps the field a reader scalar and an `Option<…>`
/// payload, so struct and enum rows keep both readers.
#[test]
fn qualified_scalar_fields_keep_readers() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        struct Obs {
            id: ::core::primitive::i32,
            label: ::std::string::String,
            note: ::core::option::Option<::alloc::string::String>,
            weight: Option<std::primitive::f64>,
            relative: Option<std::string::String>,
            #[dataframe(width = 2)]
            pinned: Vec<::std::string::String>,
            keyed: BTreeMap<::core::primitive::i32, ::std::string::String>,
        }
    });
    assert!(code.contains("fn rows_from_dataframe ("), "got:\n{code}");
    assert!(code.contains("RowRead :: Parallel"), "got:\n{code}");

    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        #[dataframe(tag = "kind")]
        enum Event {
            Named { label: ::std::string::String, pair: [::core::primitive::f64; 2] },
            Keyed { keyed: BTreeMap<::std::string::String, std::primitive::i32> },
            Empty,
        }
    });
    assert!(code.contains("fn rows_from_dataframe ("), "got:\n{code}");
    assert!(code.contains("RowRead :: Parallel"), "got:\n{code}");
}

/// Borrowed expansions write columns, but owned R columns cannot recreate
/// their borrows. Check each shape independently so one unsupported field
/// cannot mask another shape's accidentally generated reader (#2028).
#[test]
fn borrowed_expansions_have_no_struct_or_enum_reader() {
    for field in [
        quote! { values: &'a [f64; 2] },
        quote! { #[dataframe(width = 2)] values: &'a [f64] },
        quote! { #[dataframe(expand)] values: &'a [f64] },
    ] {
        for input in [
            syn::parse_quote! { struct Row<'a> { #field } },
            syn::parse_quote! {
                #[dataframe(tag = "kind")]
                enum Row<'a> { Values { #field }, Empty }
            },
        ] {
            let tokens = derive_dataframe_row(input).unwrap();
            syn::parse2::<syn::File>(tokens.clone()).unwrap();
            let code = tokens.to_string();
            assert!(!code.contains("fn rows_from_dataframe"), "{code}");
        }
    }
}

#[test]
fn borrowed_assembly_is_shared_by_the_fill_modes() {
    for input in [
        syn::parse_quote! { struct Entry { id: i32, label: String } },
        syn::parse_quote! { #[dataframe(tag = "kind")] enum Event { Id(i32), Stop } },
        syn::parse_quote! { #[dataframe(remote = "other::Entry")] struct Entry { id: i32 } },
    ] {
        let code = expand(input);
        assert_eq!(code.matches("fn __mx_assemble").count(), 1);
        let calls = if code.contains("fn from_remote_ref") {
            3
        } else {
            2
        };
        assert_eq!(code.matches("__mx_assemble (").count(), calls + 1);
    }
}

/// Extraction is shared across modes, not just generated by a common helper.
#[test]
fn one_decoder_per_parallel_capable_row() {
    for code in [
        expand(syn::parse_quote! { struct Entry { id: i32, label: String } }),
        expand(syn::parse_quote! {
            #[dataframe(tag = "kind")]
            enum Event { Entry { id: i32, label: String }, Stop }
        }),
    ] {
        assert_eq!(code.matches("fn rows_from_dataframe").count(), 1);
        assert_eq!(code.matches("column_reader (").count(), 1);
        let (before, after) = code.split_once("RowRead :: Parallel").unwrap();
        assert!(before.contains("__mx_reader . finish ()"));
        assert!(after.contains("into_par_iter"));
    }
}

/// Scalar named struct: the baseline parallel read shape (#765).
/// Both the sequential and parallel readers must be emitted, and the parallel
/// one must drive a `into_par_iter()` row-assembly region.
#[test]
fn scalar_struct_gets_parallel_reader() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        struct Measurement {
            time: f64,
            value: f64,
        }
    });
    assert!(code.contains("fn rows_from_dataframe ("));
    assert!(code.contains("RowRead :: Parallel"));
    assert!(code.contains("into_par_iter"));
}

#[test]
fn parallel_struct_reader_moves_cells_and_reads_maps_from_shared_columns() {
    let code = expand(syn::parse_quote! { struct Row {
        label: String, fixed: [String; 2], items: Vec<String>,
        #[dataframe(width = 2)] pinned: Vec<String>,
        map: BTreeMap<i32, String>,
    } });
    let (_, reader) = code.split_once("fn rows_from_dataframe (").unwrap();
    assert!(reader.contains("IndexedParallelIterator :: zip_eq"));
    for prefix in ["__col_", "__ef_", "__ev_", "__mapcol_"] {
        assert!(!reader.contains(&format!("Clone :: clone (& {prefix}")));
    }
    assert!(
        reader.contains("cloned (__mapcol_map_keys [__i] . iter ())"),
        "{reader}"
    );
}

#[test]
fn parallel_struct_reader_gathers_expanded_strings_but_copies_numbers() {
    let code = expand(syn::parse_quote! { struct Row {
        #[dataframe(expand)] names: Vec<String>,
        #[dataframe(expand)] counts: Vec<f64>,
    } });
    let (_, reader) = code.split_once("RowRead :: Parallel").unwrap();
    let (parallel, sequential) = reader.split_once("return {").map_or_else(
        || panic!("{reader}"),
        |(_, body)| body.split_once("let mut __rows").unwrap(),
    );
    assert!(!sequential.contains("gather_rows"));
    assert_eq!(parallel.matches("gather_rows").count(), 1);
    assert!(parallel.contains("names : __aev_names"), "{parallel}");
    assert!(parallel.contains("iter (& __aev_counts)"), "{parallel}");
}

/// `[T; N]` fixed-array expansion field (#782/#808): the reader regroups the
/// `pos_1`/`pos_2` columns back into the array inside the parallel loop, with
/// zero SEXP access in `into_par_iter` (the invariant #764 protects).
#[test]
fn fixed_array_struct_gets_parallel_reader() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        struct Point {
            #[dataframe(rename = "pos")]
            pos: [f64; 2],
        }
    });
    assert!(code.contains("RowRead :: Parallel"));
    assert!(code.contains("into_par_iter"));
    // Regrouped from the suffixed expansion columns.
    assert!(code.contains("pos_1"));
    assert!(code.contains("pos_2"));
}

/// `Vec<T>` + `width = N` expansion field (#782/#808): the reader flattens the
/// `scores_1`/`scores_2` Option columns per row back into the vec.
#[test]
fn pinned_vec_struct_gets_parallel_reader() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        struct Scored {
            #[dataframe(width = 2)]
            scores: Vec<i32>,
        }
    });
    assert!(code.contains("RowRead :: Parallel"));
    assert!(code.contains("into_par_iter"));
    assert!(code.contains("scores_1"));
    assert!(code.contains("scores_2"));
}

/// `Vec<T>` + `expand` auto-expansion field (#782/#808): the reader discovers
/// `tags_<i>` columns at runtime and flattens per row. Still a true parallel
/// reader (the column discovery happens on the R thread, up front).
#[test]
fn auto_expand_struct_gets_parallel_reader() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        struct Tagged {
            #[dataframe(expand)]
            tags: Vec<i32>,
        }
    });
    assert!(code.contains("RowRead :: Parallel"));
    assert!(code.contains("into_par_iter"));
}

/// Struct-flatten field (#485/#808): the struct still gets readers, but the
/// parallel variant delegates to the sequential one because the inner
/// row need not be `Send`.
#[test]
fn struct_flatten_par_delegates_to_sequential() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        struct Outer {
            id: i32,
            inner: Inner,
        }
    });
    // Inherit the sequential fallback, without a second SEXP conversion.
    assert!(code.contains("fn rows_from_dataframe ("));
    assert!(!code.contains("RowRead :: Parallel"));
}

/// Tagged enum companion (#807/#816): enums now get full readers too, including
/// a parallel per-row tag-dispatch loop. Documents that the #764 "no reader at
/// all today" framing for enums is now stale.
#[test]
fn tagged_enum_gets_parallel_reader() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        #[dataframe(tag = "_type")]
        enum Event {
            Click { x: i32, y: i32 },
            Key { code: i32 },
        }
    });
    assert!(code.contains("fn rows_from_dataframe ("));
    assert!(code.contains("RowRead :: Parallel"));
    assert!(code.contains("into_par_iter"));
}

/// Struct-path `HashMap<String, V>` map column (#764): the list-of-named-lists
/// column reads back whole via `Vec<map>: TryFromSexp` on the R thread, so the
/// struct gets both readers (it shares the scalar `pull_col` path — zero SEXP
/// access inside `into_par_iter`). Flips the pre-#764 lock-in test from #920.
#[test]
fn struct_with_string_keyed_map_field_gets_parallel_reader() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        struct Config {
            opts: ::std::collections::HashMap<String, i32>,
        }
    });
    assert!(code.contains("fn rows_from_dataframe ("));
    assert!(code.contains("RowRead :: Parallel"));
    assert!(code.contains("into_par_iter"));
}

/// `BTreeMap<String, Option<scalar>>` is also reader-capable: the
/// `Vec<map>: TryFromSexp` impl is generic over `V: TryFromSexp`, and
/// `Option<scalar>` qualifies (NULL list elements → `None`).
#[test]
fn struct_with_btreemap_option_value_gets_reader() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        struct Config {
            opts: ::std::collections::BTreeMap<String, Option<f64>>,
        }
    });
    assert!(code.contains("fn rows_from_dataframe ("));
    assert!(code.contains("RowRead :: Parallel"));
}

/// Non-`String` bare-scalar map keys (#919): the struct gets parallel `_keys`/`_values`
/// list-columns and both readers. The write side uses `Vec<Vec<K>>/Vec<Vec<V>>: IntoR`
/// (VECSXP of typed vectors); the read side zips them back into the map type per row.
#[test]
fn struct_with_non_string_keyed_map_gets_parallel_reader() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        struct Config {
            opts: ::std::collections::HashMap<i32, f64>,
        }
    });
    assert!(
        code.contains("fn rows_from_dataframe ("),
        "non-String bare-scalar map keys should produce a reader via _keys/_values columns"
    );
    assert!(
        code.contains("RowRead :: Parallel"),
        "non-String bare-scalar map keys should produce a parallel reader"
    );
    assert!(
        code.contains("opts_keys"),
        "non-String map field `opts` should expand to `opts_keys` column"
    );
    assert!(
        code.contains("opts_values"),
        "non-String map field `opts` should expand to `opts_values` column"
    );
}

/// Same as above but using an unqualified path `std::collections::BTreeMap` (no
/// leading `::`) — path form used in actual rpkg fixtures.
#[test]
fn struct_with_btreemap_int_key_unqualified_path() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        struct Tally {
            id: i32,
            tally: std::collections::BTreeMap<i32, f64>,
        }
    });
    assert!(
        code.contains("tally_keys"),
        "unqualified std::collections::BTreeMap<i32, f64> must expand to tally_keys"
    );
    assert!(
        code.contains("fn rows_from_dataframe ("),
        "unqualified BTreeMap<i32, f64> should produce a reader"
    );
}

/// Float-keyed maps (`f32`/`f64`) are rejected with a clear error.
#[test]
#[should_panic]
fn struct_with_float_keyed_map_is_rejected() {
    let _code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        struct Config {
            opts: ::std::collections::HashMap<f64, i32>,
        }
    });
}

/// Custom-hasher maps (`HashMap<K, V, S>`) are rejected from the reader path:
/// the `Vec<HashMap<String, V>>: TryFromSexp` impl only covers the default
/// hasher, so emitting a reader would not compile.
#[test]
fn struct_with_custom_hasher_map_has_no_reader() {
    let code = expand(syn::parse_quote! {
        #[derive(DataFrameRow)]
        struct Config {
            opts: ::std::collections::HashMap<String, i32, MyHasher>,
        }
    });
    assert!(
        !code.contains("fn rows_from_dataframe"),
        "custom-hasher maps lack `Vec<map>: TryFromSexp`; the reader must stay gated out"
    );
}

// region: borrowed rows (#2307)

/// The `where` clause of the derive's `DataFrameRowBorrow` impl for `row`.
fn borrow_impl_header<'c>(code: &'c str, row: &str) -> &'c str {
    let start = code
        .find(&format!("DataFrameRowBorrow for {row}"))
        .unwrap_or_else(|| panic!("no DataFrameRowBorrow impl for {row}: {code}"));
    let len = code[start..].find("fn rows_ref_into_column_list").unwrap();
    &code[start..start + len]
}

/// `for<'__mx_cond> ty: Clone`, as the derive prints it.
fn clone_bound(ty: &str) -> String {
    format!("for < '__mx_cond > {ty} : :: core :: clone :: Clone")
}

/// `for<'__mx_cond> ty: StringColumn`, as the derive prints it.
fn string_bound(ty: &str) -> String {
    format!("for < '__mx_cond > {ty} : :: miniextendr_api :: dataframe :: StringColumn")
}

/// Every value the borrowed fill clones is bounded on `Clone` behind the
/// conditional binder (so a non-`Clone` field leaves the impl inapplicable,
/// not an error), and `String` / `Option<String>` columns are bounded on
/// `StringColumn` instead and hold `&str`.
#[test]
fn struct_borrow_impl_bounds_what_the_fill_clones() {
    let code = expand(syn::parse_quote! {
        #[dataframe(tag = "kind")]
        struct Row {
            id: i32,
            name: String,
            note: Option<String>,
            inner: Inner,
            pair: [String; 2],
            #[dataframe(expand)]
            rest: Vec<Col>,
            by_key: ::std::collections::BTreeMap<i32, f64>,
            #[dataframe(skip)]
            cache: Cache,
        }
    });
    let header = borrow_impl_header(&code, "Row");
    for ty in ["i32", "Col", "f64"] {
        assert!(header.contains(&clone_bound(ty)), "{ty}: {header}");
    }
    assert!(!header.contains(&clone_bound("String")), "{header}");
    assert!(header.contains("Inner : :: miniextendr_api :: dataframe :: DataFrameRowBorrow"));
    assert!(
        code.contains("__mx_col_pair_1 : :: std :: vec :: Vec < & :: core :: primitive :: str >")
    );
    assert!(header.contains(&string_bound("String")), "{header}");
    assert!(!header.contains("Cache"), "{header}");
    assert!(!header.contains("Option < String >"), "{header}");
    assert!(
        code.contains("__mx_col_name : :: std :: vec :: Vec < & :: core :: primitive :: str >")
    );
    assert!(code.contains(
        "__mx_col_note : :: std :: vec :: Vec < :: core :: option :: Option < & :: core :: primitive :: str > >"
    ));
    assert!(!code.contains("__mx_col__tag"));
    assert!(code.contains(":: miniextendr_api :: dataframe :: repeated_tag"));
    // The auto-expand column holds slices of the rows' containers.
    assert!(code.contains("__mx_col_rest : :: std :: vec :: Vec < & [Col] >"));
}

/// A `String` column spelled by its full path still holds `&str`; a list
/// column's value is cloned.
#[test]
fn struct_borrow_impl_string_columns_by_kind() {
    let code = expand(syn::parse_quote! {
        struct Row {
            qualified: ::std::string::String,
            #[dataframe(as_list)]
            listed: Listed,
        }
    });
    let header = borrow_impl_header(&code, "Row");
    assert!(
        header.contains(&string_bound(":: std :: string :: String")),
        "{header}"
    );
    assert!(header.contains(&clone_bound("Listed")), "{header}");
}

/// Expanded and plain strings share borrowed columns. A conflict formatted
/// as text still uses an owned column and needs neither bound.
#[test]
fn enum_borrow_impl_bounds_what_the_fill_clones() {
    let code = expand(syn::parse_quote! {
        #[dataframe(tag = "kind")]
        enum Event {
            A { name: String, pair: [String; 2], inner: Inner },
            B { id: i32, pair_1: String, #[dataframe(expand)] rest: Vec<Col> },
            Empty,
        }
    });
    assert!(
        code.contains("pub _tag : :: std :: vec :: Vec < & 'static :: core :: primitive :: str >")
    );
    let header = borrow_impl_header(&code, "Event");
    assert!(!header.contains(&clone_bound("String")), "{header}");
    assert!(header.contains("Inner : :: miniextendr_api :: dataframe :: DataFrameRowBorrow"));
    for ty in ["i32", "Col"] {
        assert!(header.contains(&clone_bound(ty)), "{ty}: {header}");
    }
    assert!(header.contains(&string_bound("String")), "{header}");
    let body = &code[code.find("DataFrameRowBorrow for Event").unwrap()..];
    assert!(
        body.contains(
            "__mx_col_name : :: std :: vec :: Vec < :: core :: option :: Option < & :: core :: primitive :: str >"
        ),
        "{body}"
    );
    assert!(
        body.contains(
            "__mx_col_pair_1 : :: std :: vec :: Vec < :: core :: option :: Option < & :: core :: primitive :: str >"
        ),
        "{body}"
    );

    let code = expand(syn::parse_quote! {
        #[dataframe(conflicts = "string")]
        enum Mixed {
            Number { x: f64 },
            Text { x: String },
        }
    });
    let header = borrow_impl_header(&code, "Mixed");
    assert!(!header.contains("'__mx_cond"), "{header}");
}

/// No field in either shape needs a cloned string, including map cells,
/// padded vectors, absent variants and flattened children.
#[test]
fn string_payloads_stay_borrowed_until_assembly() {
    for input in [
        syn::parse_quote! { struct Row {
            fixed: [String; 2],
            #[dataframe(width = 2)] limited: Vec<String>,
            #[dataframe(expand)] words: Vec<String>,
            named: HashMap<String, Option<String>>,
            by_id: BTreeMap<i32, String>,
            child: Option<Child>,
        } },
        syn::parse_quote! { enum Row {
            Actual {
                fixed: [String; 2],
                #[dataframe(width = 2)] limited: Vec<String>,
                #[dataframe(expand)] words: Vec<String>,
                attrs: HashMap<String, String>,
                child: Child,
            },
            Other { fixed_1: String, limited_2: String, attrs_keys: Vec<String> },
        } },
    ] {
        let code = expand(input);
        let header = borrow_impl_header(&code, "Row");
        assert!(!header.contains(&clone_bound("String")), "{header}");
        assert!(!header.contains(&clone_bound("Vec < String >")), "{header}");
        assert!(header.contains("Child : :: miniextendr_api :: dataframe :: DataFrameRowBorrow"));
        assert!(
            header.matches(&string_bound("String")).count() >= 5,
            "{header}"
        );
    }
}

/// Every fill keeps its columns in prefixed locals, so a field named like one
/// of the fill's own bindings (`rows`, `len`) cannot shadow it.
#[test]
fn fills_keep_columns_in_prefixed_locals() {
    for input in [
        syn::parse_quote! { struct Row { rows: i32, len: String } },
        syn::parse_quote! { enum Row { A { rows: i32, len: String }, B } },
    ] {
        let tokens = derive_dataframe_row(input).unwrap();
        syn::parse2::<syn::File>(tokens.clone()).unwrap();
        let code = tokens.to_string();
        assert!(!code.contains("let mut rows"), "{code}");
        assert!(!code.contains("let mut len"), "{code}");
        assert!(!code.contains("with_capacity (len)"), "{code}");
        assert!(code.contains("rows : __mx_col_rows"), "{code}");
    }
}

// endregion

/// A conflict is stringified in aligned mode. In a split partition each
/// field keeps its own type, so the fill must borrow or clone it directly.
#[test]
fn split_bounds_are_per_variant() {
    let code = expand(syn::parse_quote! {
        #[dataframe(conflicts = "string")]
        enum Reading {
            Text { value: String },
            Count { value: i32 },
        }
    });
    let (_, split) = code
        .split_once("DataFrameRowSplitBorrow for Reading")
        .unwrap();
    let (header, fill) = split
        .split_once("fn rows_ref_into_dataframe_split")
        .unwrap();
    assert!(header.contains(&string_bound("String")), "{header}");
    assert!(header.contains(&clone_bound("i32")), "{header}");
    assert!(!header.contains(&clone_bound("Reading")), "{header}");
    assert!(fill.contains("Vec < & :: core :: primitive :: str >"));
}
