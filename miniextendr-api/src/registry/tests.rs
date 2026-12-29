use super::*;
use crate::match_arg::MatchArgAlias;

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn writer_table_contains_only_the_two_one_argument_writers() {
    let defs = writer_defs();
    let expected = [
        c"miniextendr_write_wrappers",
        c"miniextendr_write_wasm_registry",
    ];
    assert_eq!(defs.len(), expected.len());
    for (def, name) in defs.iter().zip(expected) {
        // SAFETY: the writer table uses static C string literals.
        assert_eq!(unsafe { std::ffi::CStr::from_ptr(def.name) }, name);
        assert!(def.fun.is_some());
        assert_eq!(def.numArgs, 1);
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn optional_preamble_helpers_follow_fragment_dependencies() {
    use std::borrow::Cow;
    let render = |fragment: &'static str| {
        let mut text = String::new();
        super::append_used_wrapper_helpers(&mut text, &[Cow::Borrowed(fragment)]);
        text
    };
    assert!(render("f <- function() .Call(C_f)").is_empty());

    let plain = render("f <- function() .miniextendr_value(.val, sys.call())");
    assert!(plain.contains(".miniextendr_value <- function"));
    assert!(plain.contains(".miniextendr_marked <- function"));
    let early = render("f <- function() .miniextendr_marked(.val)");
    assert!(early.contains(".miniextendr_marked <- function"));
    assert!(!early.contains(".miniextendr_value <- function"));
    assert!(!plain.contains(".miniextendr_caller_call <- function"));

    let caller = render("f <- function() .miniextendr_caller_call()");
    assert!(caller.contains(".miniextendr_caller_call <- function"));
    assert!(caller.contains(".miniextendr_arg_error <- function"));
    assert!(!caller.contains(".miniextendr_field_object <- function"));
    assert!(!caller.contains(".miniextendr_env_method <- function"));
    assert!(!caller.contains(".miniextendr_match_arg"));

    let check = render("f <- function(x) .miniextendr_arg_error('x', 'must be positive')");
    assert!(check.contains(".miniextendr_arg_error <- function"));
    assert!(!check.contains(".miniextendr_match_arg"));

    let field = render("f <- function(x) .miniextendr_field_value(x, environment())");
    assert!(field.contains(".miniextendr_field_object <- function"));
    assert!(field.contains(".miniextendr_field_value <- function"));
    assert!(field.contains(".miniextendr_marked <- function"));
    assert!(!field.contains(".miniextendr_arg_error <- function"));

    let choices = render("f <- function(x) .miniextendr_match_arg_several(x, choices, 'x')");
    assert!(choices.contains(".miniextendr_arg_error <- function"));
    assert!(choices.contains(".miniextendr_match_arg_several <- function"));
    assert!(!choices.contains(".miniextendr_match_arg <- function"));

    let scalar = render("f <- function(x) .miniextendr_match_arg(x, choices, 'x')");
    assert!(scalar.contains(".miniextendr_arg_error <- function"));
    assert!(scalar.contains(".miniextendr_match_arg <- function"));
    assert!(!scalar.contains(".miniextendr_match_arg_several <- function"));

    // The `...` check builds its own condition (#2157).
    let dots = render(
        "f <- function(x, ...) {\n  if (...length()) .miniextendr_check_dots(...names(), ...length(), \"x\")\n}",
    );
    assert!(dots.contains(".miniextendr_check_dots <- function"));
    assert!(!dots.contains(".miniextendr_arg_error <- function"));
    assert!(!scalar.contains(".miniextendr_check_dots <- function"));
}

/// Run the production class-ref placeholder resolver over `content` using
/// `entries` as the registry.
fn resolve_refs(content: &str, entries: &[ClassNameEntry]) -> String {
    let class_index = build_class_name_index(entries.iter());
    resolve_class_refs(content, &class_index).0
}

/// Two impl blocks of one type register identical entries (#1242, #1776);
/// the index collapses them instead of treating the duplicate key as an error.
#[test]
fn class_name_index_dedups_identical_entries() {
    let entries = [
        ClassNameEntry {
            rust_type: "Foo",
            r_class_name: "Foo",
            class_system: "env",
            field_syntax: false,
            read_only_fields: false,
        },
        ClassNameEntry {
            rust_type: "Foo",
            r_class_name: "Foo",
            class_system: "env",
            field_syntax: false,
            read_only_fields: false,
        },
    ];
    let index = build_class_name_index(entries.iter());
    assert_eq!(index.len(), 1);
    assert_eq!(index["Foo"].r_class_name, "Foo");
}

/// Disagreeing `class = "..."` overrides across blocks must fail loudly —
/// placeholder resolution would otherwise pick whichever entry linkme
/// ordered last.
#[test]
#[should_panic(expected = "conflicting class registrations for Rust type `Foo`")]
fn class_name_index_panics_on_conflicting_override() {
    let entries = [
        ClassNameEntry {
            rust_type: "Foo",
            r_class_name: "Foo",
            class_system: "env",
            field_syntax: false,
            read_only_fields: false,
        },
        ClassNameEntry {
            rust_type: "Foo",
            r_class_name: "FooOverride",
            class_system: "env",
            field_syntax: false,
            read_only_fields: false,
        },
    ];
    let _ = build_class_name_index(entries.iter());
}

/// R class names belong to one Rust type, regardless of the selected
/// class systems or the order linkme supplies the registrations.
#[test]
fn class_name_index_rejects_shared_r_class_names() {
    for class_system in ["env", "r6", "s3", "s4", "s7", "vctrs"] {
        let entries = [
            ClassNameEntry {
                rust_type: "First",
                r_class_name: "Shared",
                class_system: "env",
                field_syntax: false,
                read_only_fields: false,
            },
            ClassNameEntry {
                rust_type: "Second",
                r_class_name: "Shared",
                class_system,
                field_syntax: true,
                read_only_fields: false,
            },
        ];
        for ordered in [[&entries[0], &entries[1]], [&entries[1], &entries[0]]] {
            let error = std::panic::catch_unwind(|| build_class_name_index(ordered))
                .err()
                .expect("a shared R class would overwrite the other type's methods");
            let message = error.downcast_ref::<String>().unwrap();
            assert!(message.contains("R class `Shared`"), "{message}");
            assert!(message.contains("`First` (env)"), "{message}");
            assert!(
                message.contains(&format!("`Second` ({class_system})")),
                "{message}"
            );
            assert!(message.contains("class = \"...\""), "{message}");
        }
    }
}

#[test]
fn class_name_index_preserves_case_distinct_r_class_names() {
    let entries = [
        ClassNameEntry {
            rust_type: "First",
            r_class_name: "Widget",
            class_system: "env",
            field_syntax: false,
            read_only_fields: false,
        },
        ClassNameEntry {
            rust_type: "Second",
            r_class_name: "widget",
            class_system: "env",
            field_syntax: false,
            read_only_fields: false,
        },
    ];
    let index = build_class_name_index(entries.iter());
    assert_eq!(index["First"].r_class_name, "Widget");
    assert_eq!(index["Second"].r_class_name, "widget");
}

fn field_block(
    rust_type: &'static str,
    field_syntax: bool,
    read_only_fields: bool,
) -> ClassBlockEntry {
    ClassBlockEntry {
        class: ClassNameEntry {
            rust_type,
            r_class_name: rust_type,
            class_system: "s3",
            field_syntax,
            read_only_fields,
        },
        ..widget_block(1, "", "")
    }
}

/// A type's standalone sidecar accessors are written internal when one of
/// its impl blocks gives the class field syntax, exported otherwise (#1900),
/// and internal without the setters when that syntax is read-only (#2268).
#[test]
fn sidecar_accessors_follow_the_field_syntax() {
    let entry =
        |rust_type, exported, internal, internal_read_only, source_line| SidecarAccessorsEntry {
            readers: &[],
            setters: &[],
            type_path: widget_path,
            integration_system: None,
            rust_type,
            exported,
            internal,
            internal_read_only,
            helpers: FieldHelpers::default(),
            source_file: "lib.rs",
            source_line,
        };
    let accessors = [
        entry(
            "Fields",
            "exported Fields",
            "internal Fields",
            "read-only Fields",
            1,
        ),
        entry(
            "Plain",
            "exported Plain",
            "internal Plain",
            "read-only Plain",
            2,
        ),
        entry(
            "Frozen",
            "exported Frozen",
            "internal Frozen",
            "read-only Frozen",
            3,
        ),
    ];
    let classes = [
        field_block("Fields", false, false),
        field_block("Fields", true, false),
        field_block("Plain", false, false),
        field_block("Frozen", false, false),
        field_block("Frozen", true, true),
    ];
    // The name index collapses matching blocks; field policy must not.
    let index = build_class_name_index(classes.iter().map(|block| &block.class));
    assert_eq!(index.len(), 3);
    let fragments = sidecar_accessor_fragments(&accessors, &classes).unwrap();
    let contents: Vec<&str> = fragments.iter().map(|f| f.content.as_ref()).collect();
    assert_eq!(
        contents,
        ["internal Fields", "exported Plain", "read-only Frozen"]
    );
    assert!(
        fragments
            .iter()
            .all(|f| f.priority == RWrapperPriority::Sidecar)
    );
    // A type no impl block registers keeps its exported accessors.
    assert_eq!(
        sidecar_accessor_fragments(&accessors, &[]).unwrap()[0].content,
        "exported Fields"
    );
}

/// Only the impl of this concrete type can conflict with its derive.
#[test]
fn sidecar_integration_matches_the_concrete_class_impl() {
    let entry = SidecarAccessorsEntry {
        readers: &[],
        setters: &[],
        rust_type: "Widget",
        type_path: widget_path,
        integration_system: Some("s7"),
        exported: "accessors",
        internal: "",
        internal_read_only: "",
        helpers: FieldHelpers::default(),
        source_file: "fields.rs",
        source_line: 8,
    };
    let mut matched = widget_block(10, "", "");
    matched.class.class_system = "s7";
    let mut other = widget_block(12, "", "");
    other.type_path = other_widget_path;
    for blocks in [&[][..], &[matched, other][..]] {
        assert_eq!(
            sidecar_accessor_fragments(std::slice::from_ref(&entry), blocks).unwrap()[0].content,
            "accessors"
        );
    }
}

const fn named_def(name: &'static std::ffi::CStr) -> R_CallMethodDef {
    R_CallMethodDef {
        name: name.as_ptr(),
        fun: None,
        numArgs: 2,
    }
}

/// Even a later block can suppress all setters (#2292). Only an S3 class
/// with field syntax needs the bulk reader, independently of write access.
#[test]
fn sidecar_calls_follow_all_class_blocks() {
    const READERS: &[R_CallMethodDef] = &[named_def(c"get"), named_def(c"live")];
    const SETTERS: &[R_CallMethodDef] = &[named_def(c"set_a"), named_def(c"set_b")];
    let entry = SidecarAccessorsEntry {
        readers: READERS,
        setters: SETTERS,
        rust_type: "Fields",
        type_path: widget_path,
        integration_system: None,
        exported: "",
        internal: "",
        internal_read_only: "",
        helpers: FieldHelpers {
            list_def: Some(named_def(c"list")),
            assign_def: Some(named_def(c"assign")),
            ..Default::default()
        },
        source_file: "fields.rs",
        source_line: 1,
    };
    let names = |classes: &[ClassBlockEntry]| {
        let mut defs = Vec::new();
        entry.append_calls(&mut defs, classes);
        defs.into_iter()
            .map(|def| {
                // SAFETY: all the test entries carry static C strings.
                unsafe { std::ffi::CStr::from_ptr(def.name) }
                    .to_str()
                    .unwrap()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&[]), ["get", "live", "set_a", "set_b"]);
    assert_eq!(
        names(&[
            field_block("Fields", true, false),
            field_block("Other", true, true)
        ]),
        ["get", "live", "set_a", "set_b", "list"]
    );
    assert_eq!(
        names(&[
            field_block("Fields", false, false),
            field_block("Fields", true, true)
        ]),
        ["get", "live", "list"]
    );
    let mut writable = field_block("Fields", true, false);
    writable.batch_setter = true;
    assert_eq!(
        names(std::slice::from_ref(&writable)),
        ["get", "live", "set_a", "set_b", "list", "assign"]
    );
    assert_eq!(
        names(&[writable, field_block("Fields", true, true)]),
        ["get", "live", "list"]
    );
    let mut s4 = field_block("Fields", true, true);
    s4.class.class_system = "s4";
    assert_eq!(names(&[s4]), ["get", "live"]);
}

/// The `all.equal()` method of `#[derive(AllEqual)]` takes the R class
/// of the type's impl block: an S3 method for every class system (#2149).
#[test]
fn all_equal_methods_follow_the_class() {
    let entry = |rust_type| AllEqualEntry {
        call: named_def(c"equal"),
        rust_type,
        method: "\nfunction(target, current, ...) TRUE\n",
        docs: "#' Docs.",
        source_file: "lib.rs",
        source_line: 3,
        source_column: 12,
    };
    let class = |rust_type, r_class_name, class_system| ClassNameEntry {
        rust_type,
        r_class_name,
        class_system,
        field_syntax: false,
        read_only_fields: false,
    };
    let entries = [entry("Fit"), entry("Shape")];
    let classes = [class("Fit", "fit_rec", "r6"), class("Shape", "Shape", "s7")];
    let fragments = all_equal_fragments(&entries, &build_class_name_index(&classes)).unwrap();
    assert!(
        fragments
            .iter()
            .all(|f| f.priority == RWrapperPriority::TraitImpl)
    );
    assert_eq!(
        fragments[0].content,
        "# Generated from Rust derive `AllEqual` on `Fit` (lib.rs:3:12)\n\
             #' Compare two `fit_rec` objects\n\
             #'\n\
             #' Docs.\n\
             #' @method all.equal fit_rec\n\
             #' @export\n\
             all.equal.fit_rec <- function(target, current, ...) TRUE"
    );
    assert!(
        fragments[1]
            .content
            .ends_with("all.equal.Shape <- function(target, current, ...) TRUE")
    );

    // A class name R can't read as a name is quoted.
    let quoted = all_equal_fragments(
        &[entry("Fit")],
        &build_class_name_index(&[class("Fit", "fit-rec", "s3")]),
    );
    assert!(
        quoted.unwrap()[0]
            .content
            .contains("`all.equal.fit-rec` <- function")
    );
}

// region: S3 methods of S7 classes (#3031)

/// `register_s3_methods_of_s7_classes` for the S7 class `Shape` and the R6
/// class `Fit`.
fn with_s7_methods(content: &str, hand_written: &[&str]) -> String {
    let classes = [("Shape", "Shape", "s7"), ("Fit", "Fit", "r6")].map(
        |(rust_type, r_class_name, class_system)| ClassNameEntry {
            rust_type,
            r_class_name,
            class_system,
            field_syntax: false,
            read_only_fields: false,
        },
    );
    register_s3_methods_of_s7_classes(
        content,
        &build_class_name_index(classes.iter()),
        hand_written,
    )
}

/// The S3 methods of an S7 class are registered for `pkg::Class` too, however
/// they came to be registered, and nothing else is.
#[test]
fn s3_methods_of_s7_classes_get_the_qualified_name() {
    let method = "f <- function(x, ...) 1\n";
    for (tags, generic, function) in [
        (
            "#' @method format Shape\n#' @export\n",
            "format",
            "format.Shape",
        ),
        // In any order.
        (
            "#' @export\n#' @method area Shape\n#' @param x An object.\n",
            "area",
            "area.Shape",
        ),
        // Another package's generic stays lazy.
        (
            "#' @method tidy Shape\n#' @exportS3Method generics::tidy Shape\n",
            "generics::tidy",
            "tidy.Shape",
        ),
        (
            "#' @noRd\n#' @method [[ Shape\n#' @export\n",
            "\"[[\"",
            "\"[[.Shape\"",
        ),
    ] {
        assert_eq!(
            with_s7_methods(&format!("#' Prose.\n{tags}{method}"), &[]),
            format!(
                "#' Prose.\n{tags}#' @evalNamespace if (base::exists(\"Shape\", inherits = \
                 FALSE)) base::paste0('S3method({generic}, \"', Shape@package, '::', \
                 Shape@name, '\", {function})') else base::character()\n{method}"
            )
        );
        let text = format!("{}{method}", tags.replace("Shape", "Fit"));
        assert_eq!(with_s7_methods(&text, &[]), text);
    }

    for text in [
        // Unregistered.
        format!("#' @method format Shape\n{method}"),
        format!("#' @exportS3Method NULL\n{method}"),
        // The registration of a later block.
        format!("#' @method format Shape\n{method}#' @export\n{method}"),
    ] {
        assert_eq!(with_s7_methods(&text, &[]), text);
    }
}

/// An author who registers the method under the full name keeps that entry
/// alone, wherever it is.
#[test]
fn a_registration_by_hand_is_not_repeated() {
    let block = |tags: &str| {
        format!("#' @method format Shape\n#' @export\n{tags}f <- function(x, ...) 1\n")
    };
    for by_hand in [
        "#' @rawNamespace S3method(format, \"pkg::Shape\", format.Shape)\n",
        "#' @rawNamespace\n#'   S3method(\"format\",\"pkg::Shape\",format.Shape)\n",
        "#' @evalNamespace \"S3method(base::format, 'pkg::Shape', format.Shape)\"\n",
    ] {
        let text = block(by_hand);
        assert_eq!(with_s7_methods(&text, &[]), text);
        let file = format!("{by_hand}NULL\n");
        assert_eq!(with_s7_methods(&block(""), &[&file]), block(""));
    }
    // Another class, another generic, and prose are no such entry.
    for other in [
        "#' @rawNamespace S3method(format, \"pkg::Fit\", format.Fit)\nNULL\n",
        "#' @rawNamespace S3method(print, \"pkg::Shape\", print.Shape)\nNULL\n",
        "#' Registered as S3method(format, \"pkg::Shape\", format.Shape).\nNULL\n",
    ] {
        assert_ne!(with_s7_methods(&block(""), &[other]), block(""));
    }
}

/// An S7 generic takes the class object, since no S7 object is of the S3
/// class `Shape`.
#[test]
fn an_s7_generic_gets_the_class_object() {
    let line = |class: &str| format!("  S7::`method<-`(area, {class}, value = area.X)\n");
    assert_eq!(
        with_s7_methods(&line("S7::new_S3_class(\"Shape\")"), &[]),
        line("Shape")
    );
    let other = line("S7::new_S3_class(\"Fit\")");
    assert_eq!(with_s7_methods(&other, &[]), other);
}
// endregion

/// A type without a class, and a vctrs class, are refused together.
#[test]
fn all_equal_methods_need_a_pointer_class() {
    let entry = |rust_type, source_line| AllEqualEntry {
        call: named_def(c"equal"),
        rust_type,
        method: "function(target, current, ...) TRUE",
        docs: "",
        source_file: "lib.rs",
        source_line,
        source_column: 1,
    };
    let classes = [ClassNameEntry {
        rust_type: "Rec",
        r_class_name: "Rec",
        class_system: "vctrs",
        field_syntax: false,
        read_only_fields: false,
    }];
    let Err(msg) = all_equal_fragments(
        &[entry("Loose", 1), entry("Rec", 2)],
        &build_class_name_index(&classes),
    ) else {
        panic!("expected the derives to be refused");
    };
    assert_eq!(
        msg,
        "`#[derive(AllEqual)]` on `Loose` (lib.rs:1): no `#[miniextendr(env | r6 | s3 | s4 | s7)]` \
             impl block gives the type an R class, so there is no class to give the `all.equal()` method\n\
             `#[derive(AllEqual)]` on `Rec` (lib.rs:2): the objects of a vctrs class are R vectors, \
             not pointers to the Rust value, and `all.equal()` already compares them"
    );
}

fn reexport(
    package: &'static str,
    name: &'static str,
    source_file: &'static str,
    source_line: u32,
) -> ReexportEntry {
    ReexportEntry {
        package,
        name,
        source_file,
        source_line,
        source_column: 11,
    }
}

/// One block per `pkg::name` whatever the number of sites, sorted by
/// package then name, a non-syntactic name quoted (#1910).
#[test]
fn reexport_blocks_are_one_per_item_and_sorted() {
    assert!(reexport_fragment(&[]).is_none());
    let entries = [
        reexport("generics", "tidy", "models.rs", 8),
        reexport("magrittr", "%>%", "fits.rs", 4),
        reexport("generics", "tidy", "fits.rs", 3),
        reexport("generics", "glance", "fits.rs", 3),
        reexport("data.table", "fread", "io.rs", 1),
        reexport("generics", "tidy", "models.rs", 8),
    ];
    let fragment = reexport_fragment(&entries).expect("a fragment");
    assert!(fragment.priority == RWrapperPriority::Reexport);
    assert_eq!(
        fragment.content,
        "# Generated from Rust `reexport!` of `data.table::fread` (io.rs:1:11)\n\
             #' @importFrom data.table fread\n\
             #' @export\n\
             data.table::fread\n\
             \n\
             # Generated from Rust `reexport!` of `generics::glance` (fits.rs:3:11)\n\
             #' @importFrom generics glance\n\
             #' @export\n\
             generics::glance\n\
             \n\
             # Generated from Rust `reexport!` of `generics::tidy` (fits.rs:3:11) (models.rs:8:11)\n\
             #' @importFrom generics tidy\n\
             #' @export\n\
             generics::tidy\n\
             \n\
             # Generated from Rust `reexport!` of `magrittr::%>%` (fits.rs:4:11)\n\
             #' @importFrom magrittr \"%>%\"\n\
             #' @export\n\
             magrittr::`%>%`"
    );
    // The line numbers of the sites don't change the normalized file.
    let moved = [reexport("generics", "tidy", "models.rs", 80)];
    assert_eq!(
        normalize_source_locs(&reexport_fragment(&moved).unwrap().content),
        normalize_source_locs(
            &reexport_fragment(&[reexport("generics", "tidy", "models.rs", 8)])
                .unwrap()
                .content
        )
    );
}

/// The blocks bind nothing, so they pass both scans of the file.
#[test]
fn reexport_blocks_pass_the_wrapper_scans() {
    let entries = [
        reexport("generics", "tidy", "fits.rs", 3),
        reexport("magrittr", "%>%", "fits.rs", 4),
    ];
    let content = format!(
        "# Generated from Rust fn `fit` (fits.rs:9:8)\n\
             #' @export\n\
             fit <- function(x) .Call(C_fit, x)\n\n{}",
        reexport_fragment(&entries).unwrap().content
    );
    let names: Vec<&str> = wrapper_definitions(&content)
        .names
        .iter()
        .map(|n| n.name)
        .collect();
    assert_eq!(names, ["fit"]);
    assert!(detect_duplicate_wrapper_defs(&content, &std::collections::HashMap::new()).is_ok());
    assert_eq!(reexport_conflicts(&content, &[], &entries), Ok(()));
}

/// A name from two packages, and names the wrappers bind or export, are
/// refused in one message naming every site (#1910).
#[test]
fn reexport_conflicts_are_refused_together() {
    let content = concat!(
        "# Generated from Rust impl `Fit` (fits.rs:20:6)\n",
        "#' @export glance\n",
        "if (!base::exists(\"glance\", mode = \"function\")) {\n",
        "  glance <- function(x, ...) UseMethod(\"glance\")\n",
        "}\n",
        "# Generated from Rust fn `augment` (fits.rs:30:8)\n",
        "#' @export\n",
        "augment <- function(x) .Call(C_augment, x)\n",
        "# Generated from Rust fn `fit_print` (fits.rs:40:8)\n",
        "#' @rawNamespace export(tidy, \"%>%\")\n",
        "#' @method print fit\n",
        "print.fit <- function(x, ...) invisible(x)\n",
    );
    let entries = [
        reexport("generics", "tidy", "fits.rs", 3),
        reexport("broom", "tidy", "models.rs", 5),
        reexport("generics", "tidy", "models.rs", 6),
        reexport("generics", "glance", "fits.rs", 3),
        reexport("generics", "augment", "fits.rs", 3),
        reexport("generics", "interpolate", "fits.rs", 3),
    ];
    assert_eq!(
        reexport_conflicts(content, &[], &entries).unwrap_err(),
        "miniextendr: `reexport!` re-exports `tidy` from 2 packages: `broom::tidy` \
             (models.rs:5:11), `generics::tidy` (fits.rs:3:11) (models.rs:6:11). A package \
             exports one object under a name; re-export it from one of them.\n\
             miniextendr: `reexport!` re-exports `generics::augment` (fits.rs:3:11), and the \
             package also binds `augment` (a function from Rust fn `augment` (fits.rs:30:8)). \
             The package's own `augment` would hide the imported one in its namespace, so \
             `export(augment)` would export it instead. Remove the re-export, or rename the \
             package's binding (`r_name = \"...\"`, `class = \"...\"`).\n\
             miniextendr: `reexport!` re-exports `generics::glance` (fits.rs:3:11), and the \
             package also binds `glance` (a guarded generic from Rust impl `Fit` \
             (fits.rs:20:6)). The package's own `glance` would hide the imported one in its \
             namespace, so `export(glance)` would export it instead. Remove the re-export, or \
             rename the package's binding (`r_name = \"...\"`, `class = \"...\"`).\n\
             miniextendr: `reexport!` re-exports `broom::tidy` (models.rs:5:11), \
             `generics::tidy` (fits.rs:3:11) (models.rs:6:11), and the package also exports \
             `tidy` (an export from Rust fn `fit_print` (fits.rs:40:8)). `reexport!` writes the \
             export itself; drop the other one."
    );
}

fn hand_written(name: &str, text: &str) -> HandWrittenFile {
    HandWrittenFile {
        name: name.to_string(),
        text: text.to_string(),
        bindings: None,
    }
}

/// A hand-written R file that binds or exports a re-exported name is
/// refused like the wrappers, in the same message, naming the file
/// (#2205). Every name in a file is the file's, whatever its comments say.
#[test]
fn reexport_conflicts_read_hand_written_files() {
    let content = concat!(
        "# Generated from Rust fn `augment` (fits.rs:30:8)\n",
        "#' @export\n",
        "augment <- function(x) .Call(C_augment, x)\n",
    );
    let files = [
        hand_written(
            "R/augment.R",
            "augment <- function(x, ...) x\n\
                 glance_helper <- function(x) x\n",
        ),
        hand_written(
            "R/glance.R",
            "#' @export glance\n\
                 NULL\n\
                 # Generated from Rust fn `tidy` (copied.rs:1:1)\n\
                 #' Tidy a fit\n\
                 #' @export\n\
                 tidy <- function(x, ...) {\n\
                 \x20 inner <- function() NULL\n\
                 }\n",
        ),
        hand_written("R/utils.R", "interpolate = function(x) x\n"),
    ];
    let entries = [
        reexport("generics", "tidy", "fits.rs", 3),
        reexport("generics", "glance", "fits.rs", 3),
        reexport("generics", "augment", "fits.rs", 3),
        reexport("generics", "interpolate", "fits.rs", 3),
        reexport("generics", "inner", "fits.rs", 3),
    ];
    assert_eq!(
        reexport_conflicts(content, &files, &entries).unwrap_err(),
        "miniextendr: `reexport!` re-exports `generics::augment` (fits.rs:3:11), and the \
             package also binds `augment` (a function from Rust fn `augment` (fits.rs:30:8), a \
             function in R/augment.R). The package's own `augment` would hide the imported one \
             in its namespace, so `export(augment)` would export it instead. Remove the \
             re-export, or rename the package's binding (`r_name = \"...\"`, `class = \"...\"`) \
             and the one in R/augment.R.\n\
             miniextendr: `reexport!` re-exports `generics::glance` (fits.rs:3:11), and the \
             package also exports `glance` (an export in R/glance.R). `reexport!` writes the \
             export itself; drop the other one.\n\
             miniextendr: `reexport!` re-exports `generics::tidy` (fits.rs:3:11), and the \
             package also binds `tidy` (a function in R/glance.R). The package's own `tidy` \
             would hide the imported one in its namespace, so `export(tidy)` would export it \
             instead. Remove the re-export, or rename the package's `tidy` in R/glance.R."
    );
    // A file that binds other names passes.
    assert_eq!(reexport_conflicts("", &files[..1], &entries[..1]), Ok(()));
}

/// The scan reads the code files R installs from `R/`, in name order,
/// and not the wrappers being written, whatever directory they are
/// written in.
#[test]
fn hand_written_r_files_are_the_installed_code_files() {
    let root =
        std::env::temp_dir().join(format!("miniextendr-hand-written-{}", std::process::id()));
    let r_dir = root.join("R");
    std::fs::create_dir_all(r_dir.join(std::env::consts::FAMILY)).unwrap();
    let os_file = format!("{}/os.R", std::env::consts::FAMILY);
    let written: [(&str, &[u8]); 9] = [
        ("zz.R", b"zz <- function() NULL\n"),
        ("pkg-wrappers.R", b"generated <- function() NULL\n"),
        ("a.r", b"a <- function() NULL\n"),
        ("latin1.R", b"caf\xe9 <- function() \"\xe9\"\n"),
        (".hidden.R", b"hidden <- function() NULL\n"),
        ("_draft.R", b"draft <- function() NULL\n"),
        ("notes.txt", b"notes <- function() NULL\n"),
        ("pkg-wrappers.tmp", b"tmp <- function() NULL\n"),
        (&os_file, b"os <- function() NULL\n"),
    ];
    for (name, text) in written {
        std::fs::write(r_dir.join(name), text).unwrap();
    }
    let elsewhere = root.join("tmp").join("pkg-wrappers.R");

    let files = hand_written_r_files(&r_dir, &elsewhere, None);
    std::fs::remove_dir_all(&root).unwrap();

    let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(
        names,
        ["R/a.r", "R/latin1.R", &format!("R/{os_file}"), "R/zz.R"]
    );
    assert_eq!(files[1].text, "caf\u{fffd} <- function() \"\u{fffd}\"\n");
}

/// Bindings from the R writer that miss a file name it, not an `Option`.
#[cfg(not(miri))]
#[test]
fn a_file_without_parsed_bindings_is_named() {
    use crate::{IntoR, OwnedProtect, TryFromSexp, list::NamedList};

    crate::tests::with_r_thread(|| {
        let r_dir = std::env::temp_dir().join(format!(
            "miniextendr-parsed-bindings-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&r_dir).unwrap();
        for name in ["a.R", "late.R"] {
            std::fs::write(r_dir.join(name), "f <- function() NULL\n").unwrap();
        }
        let elsewhere = r_dir.join("tmp").join("pkg-wrappers.R");
        let parsed = std::collections::HashMap::from([("a.R".to_owned(), vec!["f".to_owned()])]);
        let parsed = unsafe { OwnedProtect::new(parsed.into_sexp()) };
        let parsed = NamedList::try_from_sexp(parsed.get()).unwrap();

        let read = || hand_written_r_files(&r_dir, &elsewhere, Some(&parsed));
        let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(read));
        std::fs::remove_file(r_dir.join("late.R")).unwrap();
        let files = read();
        std::fs::remove_dir_all(&r_dir).unwrap();

        let payload = refused.err().unwrap();
        let message = crate::unwind_protect::panic_payload_to_string(&*payload);
        assert!(
            message.starts_with("tools/write-wrappers.R passed no binding names for R/late.R."),
            "{message}"
        );
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].bindings.as_deref(), Some(&["f".to_owned()][..]));
    });
}

#[test]
fn raw_namespace_exports_are_read_by_name() {
    let names: Vec<&str> = raw_namespace_exports(
        "export(a, \"[[\") exportPattern(\"^x\") S3method(print, foo) if (TRUE) export(`b`)",
    )
    .collect();
    assert_eq!(names, ["a", "[[", "b"]);
}

/// Run the production scalar cross-class return wrapper resolver over
/// `content` using `entries` as the class registry.
fn resolve_return_wrappers(content: &str, entries: &[ClassNameEntry]) -> String {
    let class_index = build_class_name_index(entries.iter());
    resolve_scalar_return_wrappers(content, &class_index)
}

/// Run the production list cross-class return wrapper resolver (#1284)
/// over `content` using `entries` as the class registry.
fn resolve_list_wrappers(content: &str, entries: &[ClassNameEntry]) -> String {
    let class_index = build_class_name_index(entries.iter());
    resolve_list_return_wrappers(content, &class_index)
}

#[test]
fn test_class_ref_resolver_with_override() {
    // S7Shape is registered with r_class_name = "Shape" (override)
    let entries = [
        ClassNameEntry {
            rust_type: "S7Shape",
            r_class_name: "Shape",
            class_system: "s7",
            field_syntax: false,
            read_only_fields: false,
        },
        ClassNameEntry {
            rust_type: "S7Circle",
            r_class_name: "S7Circle",
            class_system: "s7",
            field_syntax: false,
            read_only_fields: false,
        },
    ];

    let input = r#"S7Circle <- S7::new_class("S7Circle", parent = .__MX_CLASS_REF_S7Shape__, properties = list())"#;
    let output = resolve_refs(input, &entries);
    assert_eq!(
        output,
        r#"S7Circle <- S7::new_class("S7Circle", parent = Shape, properties = list())"#
    );
}

/// A child sorts after its parent when `class = "..."` gives the parent
/// another R name than the Rust name the child's placeholder carries.
#[test]
fn renamed_s7_parent_is_defined_before_its_child() {
    let entries = [("RustShape", "Shape"), ("Circle", "Circle"), ("Dot", "Dot")].map(
        |(rust_type, r_class_name)| ClassNameEntry {
            rust_type,
            r_class_name,
            class_system: "s7",
            field_syntax: false,
            read_only_fields: false,
        },
    );
    let dot = r#"Dot <- S7::new_class("Dot", parent = .__MX_CLASS_REF_Circle__,"#;
    let circle = r#"Circle <- S7::new_class("Circle", parent = .__MX_CLASS_REF_RustShape__,"#;
    let shape = r#"Shape <- S7::new_class("Shape","#;
    let mut fragments = [dot, circle, shape]
        .map(std::borrow::Cow::Borrowed)
        .to_vec();
    sort_s7_classes(&mut fragments, &build_class_name_index(&entries));
    assert_eq!(fragments, [shape, circle, dot]);
}

/// The S7 definitions of `classes`, `(name, parent, property classes)`, sorted:
/// the names in order, and the text of each.
fn sorted_s7(classes: &[(&str, &str, &[&str])]) -> (Vec<String>, String) {
    let mut fragments: Vec<_> = classes
        .iter()
        .map(|(name, parent, properties)| {
            let parent = match *parent {
                "" => String::new(),
                parent => format!(" parent = .__MX_CLASS_REF_{parent}__,"),
            };
            let properties: Vec<String> = properties
                .iter()
                .map(|class| {
                    format!("S7::new_property(class = NULL | .__MX_CLASS_REF_OR_ANY_{class}__)")
                })
                .collect();
            std::borrow::Cow::Owned(format!(
                "{name} <- S7::new_class(\"{name}\",{parent} properties = list({}))",
                properties.join(", ")
            ))
        })
        .collect();
    let entries: Vec<ClassNameEntry> = ["A", "B", "C", "D"]
        .map(|name| ClassNameEntry {
            rust_type: name,
            r_class_name: name,
            class_system: "s7",
            field_syntax: false,
            read_only_fields: false,
        })
        .into();
    sort_s7_classes(&mut fragments, &build_class_name_index(&entries));
    let names = fragments
        .iter()
        .map(|text| text.split(' ').next().unwrap().to_string())
        .collect();
    (names, resolve_refs(&fragments.join("\n"), &entries))
}

/// R evaluates a property's class while it defines the S7 class (#3023).
#[test]
fn s7_classes_follow_the_classes_of_their_properties() {
    // A class that needs nothing keeps its place among the others.
    let (names, _) = sorted_s7(&[("A", "", &["B"]), ("B", "", &["C", "C"]), ("C", "", &[])]);
    assert_eq!(names, ["C", "B", "A"]);
    let (names, text) = sorted_s7(&[("A", "B", &["C"]), ("B", "", &[]), ("C", "B", &["Other"])]);
    assert_eq!(names, ["B", "C", "A"]);
    assert!(
        text.contains("A <- S7::new_class(\"A\", parent = B, properties = list(S7::new_property(class = NULL | C)))"),
        "{text}"
    );
    // A type without a class accepts anything, wherever it stands.
    assert_eq!(text.matches("S7::class_any").count(), 1, "{text}");
}

#[test]
fn a_cycle_of_s7_properties_gives_up_one_of_them() {
    let any = "class = NULL | S7::class_any)";
    // Itself.
    let (names, text) = sorted_s7(&[("A", "", &["A", "B"]), ("B", "", &[])]);
    assert_eq!(names, ["B", "A"]);
    assert_eq!(
        (text.matches(any).count(), text.matches("| B)").count()),
        (1, 1),
        "{text}"
    );

    // Each other: the first in source order gives way. `D` waits for the
    // cycle and keeps its constraint.
    let (names, text) = sorted_s7(&[
        ("D", "", &["A"]),
        ("A", "", &["B"]),
        ("B", "", &["C"]),
        ("C", "", &["A"]),
    ]);
    assert_eq!(names, ["A", "D", "C", "B"]);
    assert_eq!(text.matches(any).count(), 1, "{text}");
    assert!(text.contains("A <- S7::new_class(\"A\", properties = list(S7::new_property(class = NULL | S7::class_any)))"), "{text}");

    // A parent has no fallback, so the property next to it gives way.
    let (names, text) = sorted_s7(&[("A", "B", &[]), ("B", "", &["A"])]);
    assert_eq!(names, ["B", "A"]);
    assert!(text.contains("parent = B"), "{text}");
    assert_eq!(text.matches(any).count(), 1, "{text}");

    // Nothing can order two parents of each other; R names the missing one.
    let (names, _) = sorted_s7(&[("A", "B", &[]), ("B", "A", &[]), ("C", "", &[])]);
    assert_eq!(names, ["A", "B", "C"]);
}

/// Classes of several systems can share a generic, which the first of them
/// creates, so a class that waits for no other keeps its place among them all.
#[test]
fn only_an_s7_class_that_waits_moves() {
    let s7 = |name: &str, parent: &str| {
        format!("{name} <- S7::new_class(\"{name}\",{parent} properties = list())")
    };
    let [child, first, base, last] = [
        s7("Child", " parent = Base,"),
        s7("First", ""),
        s7("Base", ""),
        s7("Last", ""),
    ];
    let [r6, s3, function] = ["R6One <- R6::R6Class(", "s3_one <- 1", "f <- function() 1"];
    let mut fragments = [&child, r6, &first, s3, &base, &last, function]
        .map(|text| std::borrow::Cow::Owned(text.to_string()))
        .to_vec();
    sort_s7_classes(&mut fragments, &std::collections::HashMap::new());
    assert_eq!(
        fragments,
        [r6, first.as_str(), s3, &base, &child, &last, function]
    );
}

#[test]
fn s7_conversions_are_written_after_every_class() {
    let mut early = class_block("Gadget", || "pkg::Gadget", "s7", 5, "\nGadget <- 1\n");
    early.conversions = "\nS7::`method<-`(S7::convert, list(Widget, Gadget), value = f)\n";
    let mut second = class_block("Gadget", || "pkg::Gadget", "s7", 50, "\n\n");
    second.conversions = "\nS7::`method<-`(S7::convert, list(Gadget, Widget), value = g)\n";
    let late = class_block("Widget", widget_path, "s7", 10, "\nWidget <- 2\n");
    let mut fragments =
        merge_class_blocks(&[early, second, late], &[]).unwrap_or_else(|msg| panic!("{msg}"));
    sort_wrapper_entries(&mut fragments);
    let texts: Vec<&str> = fragments.iter().map(|f| f.content.as_ref()).collect();
    assert_eq!(
        texts,
        [
            "# Generated from Rust impl `Gadget` (lib.rs:5:6)\nGadget <- 1",
            "# Generated from Rust impl `Widget` (lib.rs:10:6)\nWidget <- 2",
            "# Generated from Rust impl `Gadget` (lib.rs:5:6)\n\
             S7::`method<-`(S7::convert, list(Widget, Gadget), value = f)",
            "# Generated from Rust impl `Gadget` (lib.rs:50:6)\n\
             S7::`method<-`(S7::convert, list(Gadget, Widget), value = g)",
        ]
    );
}

#[test]
fn test_class_ref_resolver_multiple_placeholders() {
    let entries = [
        ClassNameEntry {
            rust_type: "Point2D",
            r_class_name: "Point2D",
            class_system: "s7",
            field_syntax: false,
            read_only_fields: false,
        },
        ClassNameEntry {
            rust_type: "Point3D",
            r_class_name: "Point3D",
            class_system: "s7",
            field_syntax: false,
            read_only_fields: false,
        },
    ];

    let input =
        "S7::method(convert, list(.__MX_CLASS_REF_Point2D__, Point3D)) <- function(from, to) {}";
    let output = resolve_refs(input, &entries);
    assert_eq!(
        output,
        "S7::method(convert, list(Point2D, Point3D)) <- function(from, to) {}"
    );
}

#[test]
fn test_class_ref_resolver_unresolved_falls_back_to_rust_name() {
    let entries: [ClassNameEntry; 0] = [];
    let input = "parent = .__MX_CLASS_REF_UnknownClass__";
    let output = resolve_refs(input, &entries);
    // Falls back to the bare Rust name
    assert_eq!(output, "parent = UnknownClass");
}

#[test]
fn test_class_ref_resolver_verbatim_passthrough() {
    // Strings that are NOT bare identifiers should not have been wrapped in
    // a placeholder, so they pass through the resolver unchanged.
    let entries: [ClassNameEntry; 0] = [];
    let input = "parent = S7::class_any";
    let output = resolve_refs(input, &entries);
    assert_eq!(output, "parent = S7::class_any");
}

#[test]
fn test_is_bare_identifier_via_resolver() {
    // A placeholder for a bare identifier should be resolved.
    let entries = [ClassNameEntry {
        rust_type: "MyClass",
        r_class_name: "MyClass",
        class_system: "r6",
        field_syntax: false,
        read_only_fields: false,
    }];
    let input = "inherit = .__MX_CLASS_REF_MyClass__";
    let output = resolve_refs(input, &entries);
    assert_eq!(output, "inherit = MyClass");
}

// #203 — OR_ANY variant: S7 property class constraints should fall back
// silently to S7::class_any when the type isn't a registered S7 class.

#[test]
fn or_any_resolves_registered_s7_class() {
    let entries = [ClassNameEntry {
        rust_type: "S7PropInner",
        r_class_name: "S7PropInner",
        class_system: "s7",
        field_syntax: false,
        read_only_fields: false,
    }];
    let input = "class = .__MX_CLASS_REF_OR_ANY_S7PropInner__";
    let output = resolve_refs(input, &entries);
    assert_eq!(output, "class = S7PropInner");
}

#[test]
fn or_any_unregistered_type_falls_back_to_class_any_silently() {
    // No entry for SEXP, PathBuf, Json, etc.
    let entries: [ClassNameEntry; 0] = [];
    let input = "class = .__MX_CLASS_REF_OR_ANY_SEXP__";
    let output = resolve_refs(input, &entries);
    assert_eq!(output, "class = S7::class_any");
}

#[test]
fn or_any_registered_non_s7_type_falls_back_to_class_any() {
    // A type registered as an R6 class can't serve as an S7 class
    // constraint — S7 would error at load time. Quiet fallback avoids
    // that footgun.
    let entries = [ClassNameEntry {
        rust_type: "R6Counter",
        r_class_name: "R6Counter",
        class_system: "r6",
        field_syntax: false,
        read_only_fields: false,
    }];
    let input = "class = .__MX_CLASS_REF_OR_ANY_R6Counter__";
    let output = resolve_refs(input, &entries);
    assert_eq!(output, "class = S7::class_any");
}

#[test]
fn an_unregistered_constructor_uses_the_package_imports() {
    let (rendered, missing) = resolve_class_refs(
        ".__MX_CLASS_REF_CTOR.Imported__(.ptr = .val)",
        &Default::default(),
    );
    assert_eq!(
        rendered,
        r#"base::get("Imported", envir = .miniextendr_namespace)(.ptr = .val)"#
    );
    assert!(missing.contains("Imported"));
}

/// A loud placeholder no class registers is written as its bare Rust name and
/// returned, once, for the writer to report unless the package's R files bind
/// it (#2387); the quiet forms and resolved names are not returned.
#[test]
fn loud_class_ref_unresolved_is_returned_for_the_writer() {
    let entries = [ClassNameEntry {
        rust_type: "Known",
        r_class_name: "Known",
        class_system: "s7",
        field_syntax: false,
        read_only_fields: false,
    }];
    let class_index = build_class_name_index(entries.iter());
    let input = "parent = .__MX_CLASS_REF_HandShape__, again = .__MX_CLASS_REF_HandShape__, \
                 known = .__MX_CLASS_REF_Known__, bare = .__MX_CLASS_REF_OR_BARE_Tag__, \
                 any = .__MX_CLASS_REF_OR_ANY_Prop__, other = .__MX_CLASS_REF_Absent__";
    let (output, unresolved) = resolve_class_refs(input, &class_index);
    assert_eq!(
        output,
        "parent = HandShape, again = HandShape, known = Known, bare = Tag, \
         any = S7::class_any, other = Absent"
    );
    assert_eq!(
        unresolved.into_iter().collect::<Vec<_>>(),
        ["Absent", "HandShape"]
    );
}

#[test]
fn mixed_placeholders_resolve_independently() {
    // A single wrapper can mix both variants — `inherit = parent` (loud)
    // and `class = prop_type` (quiet). Verify each takes its own path.
    let entries = [
        ClassNameEntry {
            rust_type: "Parent",
            r_class_name: "Parent",
            class_system: "s7",
            field_syntax: false,
            read_only_fields: false,
        },
        // PropInner deliberately missing → should resolve to class_any.
    ];
    let input = "inherit = .__MX_CLASS_REF_Parent__, class = .__MX_CLASS_REF_OR_ANY_PropInner__";
    let output = resolve_refs(input, &entries);
    assert_eq!(output, "inherit = Parent, class = S7::class_any");
}

#[test]
fn return_wrapper_resolves_r6_constructor() {
    let entries = [ClassNameEntry {
        rust_type: "R6Board",
        r_class_name: "R6Board",
        class_system: "r6",
        field_syntax: false,
        read_only_fields: false,
    }];
    let input = "return(.__MX_WRAP_RETURN_R6Board__(.val))";
    let output = resolve_return_wrappers(input, &entries);
    assert_eq!(
        output,
        "return(.miniextendr_namespace$R6Board$new(.ptr = .val))"
    );
}

#[test]
fn return_wrapper_resolves_s7_override_constructor() {
    let entries = [ClassNameEntry {
        rust_type: "S7Board",
        r_class_name: "PrettyBoard",
        class_system: "s7",
        field_syntax: false,
        read_only_fields: false,
    }];
    let input = ".__MX_WRAP_RETURN_S7Board__(.val)";
    let output = resolve_return_wrappers(input, &entries);
    assert_eq!(output, ".miniextendr_namespace$PrettyBoard(.ptr = .val)");
}

#[test]
fn return_wrapper_resolves_s4_constructor() {
    let entries = [ClassNameEntry {
        rust_type: "S4Board",
        r_class_name: "S4Board",
        class_system: "s4",
        field_syntax: false,
        read_only_fields: false,
    }];
    let input = ".__MX_WRAP_RETURN_S4Board__(.val)";
    let output = resolve_return_wrappers(input, &entries);
    assert_eq!(output, "methods::new(\"S4Board\", ptr = .val)");
}

#[test]
fn return_wrapper_resolves_attribute_classes() {
    let entries = [
        ClassNameEntry {
            rust_type: "S3Board",
            r_class_name: "S3Board",
            class_system: "s3",
            field_syntax: false,
            read_only_fields: false,
        },
        ClassNameEntry {
            rust_type: "EnvBoard",
            r_class_name: "EnvBoard",
            class_system: "env",
            field_syntax: false,
            read_only_fields: false,
        },
    ];
    let input = "a <- .__MX_WRAP_RETURN_S3Board__(.val)\nb <- .__MX_WRAP_RETURN_EnvBoard__(.ptr)";
    let output = resolve_return_wrappers(input, &entries);
    assert_eq!(
        output,
        "a <- structure(.val, class = \"S3Board\")\nb <- structure(.ptr, class = \"EnvBoard\")"
    );
}

#[test]
fn return_wrapper_unregistered_type_falls_back_to_value() {
    let entries: [ClassNameEntry; 0] = [];
    let input = ".__MX_WRAP_RETURN_JsonValue__(.val)";
    let output = resolve_return_wrappers(input, &entries);
    assert_eq!(output, ".val");
}

// #1284 — list-shaped cross-class return markers (`Vec<Class>` returns).

/// CRITICAL non-overlap pin: the scalar resolver rewrites *unrecognized*
/// names of its own prefix to the bare expression, so if the list marker
/// shared the `.__MX_WRAP_RETURN_` prefix the scalar pass would consume
/// and destroy it before the list pass ran. The `LIST_` infix keeps the
/// families disjoint — the scalar resolver must leave list markers
/// completely untouched (and vice versa).
#[test]
fn scalar_resolver_leaves_list_markers_untouched() {
    let entries = [ClassNameEntry {
        rust_type: "R6Board",
        r_class_name: "R6Board",
        class_system: "r6",
        field_syntax: false,
        read_only_fields: false,
    }];
    let input = "a <- .__MX_WRAP_LIST_RETURN_R6Board__(.val)";
    let output = resolve_return_wrappers(input, &entries);
    assert_eq!(output, input, "scalar pass must not consume list markers");
}

#[test]
fn list_resolver_leaves_scalar_markers_untouched() {
    let entries = [ClassNameEntry {
        rust_type: "R6Board",
        r_class_name: "R6Board",
        class_system: "r6",
        field_syntax: false,
        read_only_fields: false,
    }];
    let input = "a <- .__MX_WRAP_RETURN_R6Board__(.val)";
    let output = resolve_list_wrappers(input, &entries);
    assert_eq!(output, input, "list pass must not consume scalar markers");
}

/// Both passes over content mixing the two families resolve each marker
/// with its own resolver, in either pass order.
#[test]
fn scalar_and_list_markers_resolve_independently() {
    let entries = [ClassNameEntry {
        rust_type: "R6Board",
        r_class_name: "R6Board",
        class_system: "r6",
        field_syntax: false,
        read_only_fields: false,
    }];
    let input =
        "a <- .__MX_WRAP_RETURN_R6Board__(.val)\nb <- .__MX_WRAP_LIST_RETURN_R6Board__(.val)";
    let expected = "a <- .miniextendr_namespace$R6Board$new(.ptr = .val)\nb <- lapply(.val, function(.el) .miniextendr_namespace$R6Board$new(.ptr = .el))";

    let scalar_first = resolve_list_wrappers(&resolve_return_wrappers(input, &entries), &entries);
    let list_first = resolve_return_wrappers(&resolve_list_wrappers(input, &entries), &entries);
    assert_eq!(scalar_first, expected);
    assert_eq!(list_first, expected);
}

#[test]
fn list_return_wrapper_resolves_r6_lapply() {
    let entries = [ClassNameEntry {
        rust_type: "R6Board",
        r_class_name: "R6Board",
        class_system: "r6",
        field_syntax: false,
        read_only_fields: false,
    }];
    let input = "return(.__MX_WRAP_LIST_RETURN_R6Board__(.val))";
    let output = resolve_list_wrappers(input, &entries);
    assert_eq!(
        output,
        "return(lapply(.val, function(.el) .miniextendr_namespace$R6Board$new(.ptr = .el)))"
    );
}

#[test]
fn list_return_wrapper_resolves_s7_override_lapply() {
    let entries = [ClassNameEntry {
        rust_type: "S7Board",
        r_class_name: "PrettyBoard",
        class_system: "s7",
        field_syntax: false,
        read_only_fields: false,
    }];
    let input = ".__MX_WRAP_LIST_RETURN_S7Board__(.val)";
    let output = resolve_list_wrappers(input, &entries);
    assert_eq!(
        output,
        "lapply(.val, function(.el) .miniextendr_namespace$PrettyBoard(.ptr = .el))"
    );
}

#[test]
fn list_return_wrapper_resolves_s4_lapply() {
    let entries = [ClassNameEntry {
        rust_type: "S4Board",
        r_class_name: "S4Board",
        class_system: "s4",
        field_syntax: false,
        read_only_fields: false,
    }];
    let input = ".__MX_WRAP_LIST_RETURN_S4Board__(.val)";
    let output = resolve_list_wrappers(input, &entries);
    assert_eq!(
        output,
        "lapply(.val, function(.el) methods::new(\"S4Board\", ptr = .el))"
    );
}

#[test]
fn list_return_wrapper_resolves_attribute_classes_lapply() {
    let entries = [
        ClassNameEntry {
            rust_type: "S3Board",
            r_class_name: "S3Board",
            class_system: "s3",
            field_syntax: false,
            read_only_fields: false,
        },
        ClassNameEntry {
            rust_type: "EnvBoard",
            r_class_name: "EnvBoard",
            class_system: "env",
            field_syntax: false,
            read_only_fields: false,
        },
    ];
    let input =
        "a <- .__MX_WRAP_LIST_RETURN_S3Board__(.val)\nb <- .__MX_WRAP_LIST_RETURN_EnvBoard__(.ptr)";
    let output = resolve_list_wrappers(input, &entries);
    assert_eq!(
        output,
        "a <- lapply(.val, function(.el) structure(.el, class = \"S3Board\"))\nb <- lapply(.ptr, function(.el) structure(.el, class = \"EnvBoard\"))"
    );
}

#[test]
fn optional_class_list_only_wraps_present_elements_of_registered_types() {
    for (system, constructor) in [
        ("r6", ".miniextendr_namespace$Board$new(.ptr = .el)"),
        ("s7", ".miniextendr_namespace$Board(.ptr = .el)"),
        ("s4", "methods::new(\"Board\", ptr = .el)"),
        ("s3", "structure(.el, class = \"Board\")"),
    ] {
        let entries = [ClassNameEntry {
            rust_type: "RustBoard",
            r_class_name: "Board",
            class_system: system,
            field_syntax: false,
            read_only_fields: false,
        }];
        let input = ".__MX_WRAP_LIST_RETURN_OPTIONAL.RustBoard__(.val)";
        assert_eq!(resolve_return_wrappers(input, &entries), input);
        assert_eq!(
            resolve_list_wrappers(input, &entries),
            format!("lapply(.val, function(.el) if (is.null(.el)) NULL else {constructor})")
        );
    }

    let input = ".__MX_WRAP_LIST_RETURN_OPTIONAL.UserId__(.val)";
    assert_eq!(resolve_list_wrappers(input, &[]), ".val");
}

#[test]
fn list_return_wrapper_unregistered_type_falls_back_to_bare_list() {
    let entries: [ClassNameEntry; 0] = [];
    let input = ".__MX_WRAP_LIST_RETURN_JsonValue__(.val)";
    let output = resolve_list_wrappers(input, &entries);
    assert_eq!(output, ".val");
}

// region: wrappers_file_content header (#1552)

#[test]
fn wrappers_file_header_carries_version_and_body_digest() {
    // FNV-1a 64 reference vectors: "" and "a".
    assert_eq!(
        crate::abi::fnv1a_64(b"", crate::abi::FNV1A_64_OFFSET),
        0xcbf29ce484222325
    );
    assert_eq!(
        crate::abi::fnv1a_64(b"a", crate::abi::FNV1A_64_OFFSET),
        0xaf63dc4c8601ec8c
    );

    let content = wrappers_file_content("a");
    let mut lines = content.lines();
    assert_eq!(lines.next(), Some(WRAPPERS_FILE_MARKER));
    assert_eq!(
        lines.next(),
        Some(concat!(
            "# miniextendr-api ",
            env!("CARGO_PKG_VERSION"),
            " | fnv1a-64 of the normalized lines below: af63dc4c8601ec8c"
        ))
    );
    assert_eq!(lines.next(), Some("a"));
    assert_eq!(lines.next(), None);
}

#[test]
fn wrappers_file_header_ignores_source_position_shifts() {
    let old = "# Generated from Rust fn `foo` (lib.rs:10:5)\nfoo <- function() 1\n";
    let new = "# Generated from Rust fn `foo` (lib.rs:42:8)\nfoo <- function() 1\n";
    let header = |s: &str| wrappers_file_content(s).lines().nth(1).unwrap().to_string();
    assert_eq!(header(old), header(new));
    assert!(wrappers_semantically_equal(
        &wrappers_file_content(old),
        &wrappers_file_content(new)
    ));

    let changed = "# Generated from Rust fn `foo` (lib.rs:10:5)\nfoo <- function() 2\n";
    assert_ne!(header(old), header(changed));
}

// endregion

// region: normalize_source_locs unit tests (#528)

#[test]
fn normalize_source_locs_noop_on_plain_text() {
    // No `.rs:N:M` pattern — should return the input string unchanged (Borrowed).
    let input = "# just a comment\nfoo <- function() {}\n";
    let result = normalize_source_locs(input);
    assert_eq!(result.as_ref(), input);
    // Verify it's the zero-allocation borrowed path.
    assert!(matches!(result, std::borrow::Cow::Borrowed(_)));
}

#[test]
fn normalize_source_locs_skips_calls_but_keeps_nested_attributions() {
    let calls = "f(g(x), h(λ))\n".repeat(4096);
    let input = format!("{calls}(bad\nfile.rs:1:2) ((src/λ.rs:3:4)) (tail)");
    let expected = format!("{calls}(bad\nfile.rs:1:2) ((src/λ.rs:_:_)) (tail)");
    assert_eq!(normalize_source_locs(&input), expected);
}

#[test]
fn normalize_source_locs_single_attribution() {
    let input = "# Generated from Rust fn `foo` (lib.rs:42:8)";
    let result = normalize_source_locs(input);
    assert_eq!(
        result.as_ref(),
        "# Generated from Rust fn `foo` (lib.rs:_:_)"
    );
}

#[test]
fn normalize_source_locs_multiple_attributions() {
    let input = concat!(
        "# (conversions.rs:1:5)\n",
        "foo <- function() {}\n",
        "# (conversions.rs:158:8)\n",
        "bar <- function() {}\n",
    );
    let result = normalize_source_locs(input);
    assert_eq!(
        result.as_ref(),
        concat!(
            "# (conversions.rs:_:_)\n",
            "foo <- function() {}\n",
            "# (conversions.rs:_:_)\n",
            "bar <- function() {}\n",
        )
    );
}

#[test]
fn normalize_source_locs_does_not_match_extra_colon() {
    // `(lib.rs:1:5:6)` — four components — is NOT a valid attribution; leave alone.
    let input = "(lib.rs:1:5:6)";
    let result = normalize_source_locs(input);
    // The pattern `(lib.rs:1:5` matches, but then we expect `)` after the col
    // digits and find `:` instead — so it should NOT be replaced.
    assert_eq!(result.as_ref(), input);
}

#[test]
fn normalize_source_locs_does_not_match_without_parens() {
    // Bare `lib.rs:1:5` without surrounding parens — leave untouched.
    let input = "lib.rs:1:5";
    let result = normalize_source_locs(input);
    assert_eq!(result.as_ref(), input);
    assert!(matches!(result, std::borrow::Cow::Borrowed(_)));
}

#[test]
fn wrappers_semantically_equal_position_only_diff() {
    // Two wrappers identical except for line:col are semantically equal.
    let old = "# Generated from Rust fn `foo` (lib.rs:42:8)\nfoo <- function() {}\n";
    let new = "# Generated from Rust fn `foo` (lib.rs:99:8)\nfoo <- function() {}\n";
    assert!(wrappers_semantically_equal(old, new));
}

#[test]
fn wrappers_semantically_equal_content_diff() {
    // A real semantic change (different function body) is NOT equal.
    let old = "# Generated from Rust fn `foo` (lib.rs:42:8)\nfoo <- function() { 1L }\n";
    let new = "# Generated from Rust fn `foo` (lib.rs:42:8)\nfoo <- function() { 2L }\n";
    assert!(!wrappers_semantically_equal(old, new));
}

/// An impl block one line further down moves its method comments and
/// sidecar headers too; the wrappers still compare equal.
#[test]
fn wrappers_semantically_equal_impl_method_position_only_diff() {
    let old = "# Generated from Rust impl `Counter` (lib.rs:112:6)\n\
                   Counter <- R6::R6Class(\"Counter\",\n  public = list(\n    \
                   # Counter::new (lib.rs:114:12)\n    initialize = function() {}\n  ))\n\
                   # Counter::get (lib.rs:118:12)\n\
                   # Generated from Rust source (lib.rs:20:5)\n";
    let new = "# Generated from Rust impl `Counter` (lib.rs:113:6)\n\
                   Counter <- R6::R6Class(\"Counter\",\n  public = list(\n    \
                   # Counter::new (lib.rs:115:12)\n    initialize = function() {}\n  ))\n\
                   # Counter::get (lib.rs:119:12)\n\
                   # Generated from Rust source (lib.rs:21:5)\n";
    assert!(wrappers_semantically_equal(old, new));
}

/// Every position a generated wrappers file carries in a comment is one
/// the writer normalizes, so moving Rust lines never rewrites the file.
/// Reads the tracked cross-package wrappers, which real builds produced.
#[test]
fn generated_comment_positions_are_normalized() {
    // A position ends the comment: `(48:8)`, `line 4:5`, `(lib.rs:_:_)`
    // once normalized. R code in a comment (`var(1:10)`) is not one.
    fn ends_with_line_col(line: &str) -> bool {
        let last = line.rsplit(' ').next().unwrap_or_default();
        let last = last
            .strip_prefix('(')
            .and_then(|l| l.strip_suffix(')'))
            .unwrap_or(last);
        let mut parts = last.rsplit(':');
        let is_number = |part: Option<&str>| {
            part.is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        };
        is_number(parts.next()) && is_number(parts.next())
    }
    let manifest = env!("CARGO_MANIFEST_DIR");
    for file in [
        "../tests/cross-package/producer.pkg/R/producer.pkg-wrappers.R",
        "../tests/cross-package/consumer.pkg/R/consumer.pkg-wrappers.R",
    ] {
        let path = std::path::Path::new(manifest).join(file);
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let normalized = normalize_source_locs(&text);
        let stale: Vec<&str> = normalized
            .lines()
            .map(str::trim_start)
            .filter(|line| line.starts_with("# ") && ends_with_line_col(line))
            .collect();
        assert!(
            stale.is_empty(),
            "{}: positions without a file name: {stale:#?}",
            path.display()
        );
    }
}

#[test]
fn wrappers_semantically_equal_both_position_and_content_diff() {
    // Both positions and content differ — still NOT equal.
    let old = "# Generated from Rust fn `foo` (lib.rs:1:1)\nfoo <- function() { 1L }\n";
    let new = "# Generated from Rust fn `bar` (lib.rs:9:1)\nbar <- function() { 2L }\n";
    assert!(!wrappers_semantically_equal(old, new));
}

// endregion

// region: generic doc marker tests

#[test]
fn test_parse_generic_doc_marker_s7() {
    let marker = r#".__MX_GENERIC_DOC__(kind="S7", generic="get_value", class="MyClass", export=true, dispatch="x", no_dots=false)"#;
    let result = parse_generic_doc_marker(marker);
    assert!(result.is_some());
    let (kind, generic, class, export, dispatch, no_dots) = result.unwrap();
    assert_eq!(kind, "S7");
    assert_eq!(generic, "get_value");
    assert_eq!(class, "MyClass");
    assert!(export);
    assert_eq!(dispatch, "x");
    assert!(!no_dots);
}

#[test]
fn test_parse_generic_doc_marker_s4() {
    let marker =
        r#".__MX_GENERIC_DOC__(kind="S4", generic="s4_get", class="Counter", export=true)"#;
    let result = parse_generic_doc_marker(marker);
    assert!(result.is_some());
    let (kind, generic, class, export, dispatch, no_dots) = result.unwrap();
    assert_eq!(kind, "S4");
    assert_eq!(generic, "s4_get");
    assert_eq!(class, "Counter");
    assert!(export);
    assert_eq!(dispatch, "x"); // default
    assert!(!no_dots); // default
}

#[test]
fn test_resolve_generic_doc_markers_single_class() {
    let input = concat!(
        r#".__MX_GENERIC_DOC__(kind="S7", generic="get_value", class="MyClass", export=true, dispatch="x", no_dots=false)"#,
        "\n",
        "if (!exists(\"get_value\", mode = \"function\")) {\n",
        "  get_value <- S7::new_generic(\"get_value\", \"x\", function(x, ...) S7::S7_dispatch())\n",
        "}\n",
    );
    let output = resolve_generic_doc_markers(input.to_string(), &[]);

    // Marker must be gone
    assert!(!output.contains(".__MX_GENERIC_DOC__"));
    // Standalone page must have bare @name
    assert!(output.contains("#' @name get_value"));
    // Must list the class
    assert!(output.contains("\\link{MyClass}"));
    // Must have NULL anchor
    assert!(output.contains("\nNULL\n"));
    // Generic guard must survive
    assert!(output.contains("if (!exists(\"get_value\""));
}

#[test]
fn test_resolve_generic_doc_markers_two_classes_one_generic() {
    // Two classes sharing one generic: both appear in the listing, only one doc page.
    let input = concat!(
        r#".__MX_GENERIC_DOC__(kind="S7", generic="get_value", class="ClassA", export=true, dispatch="x", no_dots=false)"#,
        "\n",
        "line_a\n",
        r#".__MX_GENERIC_DOC__(kind="S7", generic="get_value", class="ClassB", export=true, dispatch="x", no_dots=false)"#,
        "\n",
        "line_b\n",
    );
    let output = resolve_generic_doc_markers(input.to_string(), &[]);

    // No markers remain
    assert!(!output.contains(".__MX_GENERIC_DOC__"));
    // Only one @name line
    let name_count = output.matches("#' @name get_value").count();
    assert_eq!(
        name_count, 1,
        "expected exactly one @name get_value, got {name_count}"
    );
    // Both classes listed
    assert!(output.contains("\\link{ClassA}"));
    assert!(output.contains("\\link{ClassB}"));
    // Other lines survive
    assert!(output.contains("line_a"));
    assert!(output.contains("line_b"));
}

#[test]
fn test_resolve_generic_doc_markers_external_generic_excluded() {
    // External generics (has_generic_override) do NOT emit markers.
    // Verify that content without any markers passes through unchanged.
    let input = "if (!exists(\"size\", mode = \"function\")) {\n  size <- S7::new_external_generic(\"vctrs\", \"size\")\n}\n";
    let output = resolve_generic_doc_markers(input.to_string(), &[]);
    // Content should be identical (the line-by-line reconstruction adds \n)
    let output_trimmed: Vec<&str> = output.lines().collect();
    let input_trimmed: Vec<&str> = input.lines().collect();
    assert_eq!(output_trimmed, input_trimmed);
}

#[test]
fn test_resolve_generic_doc_markers_no_dots() {
    let input = concat!(
        r#".__MX_GENERIC_DOC__(kind="S7", generic="strict_fn", class="A", export=true, dispatch="x", no_dots=true)"#,
        "\n",
    );
    let output = resolve_generic_doc_markers(input.to_string(), &[]);
    // no_dots=true → @param ... must NOT appear in the standalone block
    assert!(!output.contains("@param ..."));
    // @param x must appear
    assert!(output.contains("@param x"));
}

/// `R CMD check --as-cran` reports a page with arguments and no usage section.
#[test]
fn generic_pages_have_the_usage_of_their_generic() {
    for (kind, generic, dispatch, no_dots, usage) in [
        ("S7", "area", "x", false, "area(x, ...)"),
        ("S7", "total", "x", true, "total(x)"),
        ("S7", "combine", "x,y", false, "combine(x, y, ...)"),
        ("S4", "s4_get", "x", false, "s4_get(x, ...)"),
        ("S7", "%cat%", "x", false, r"`\%cat\%`(x, ...)"),
        ("S7", "[[", "_data", false, "`[[`(`_data`, ...)"),
    ] {
        let marker = format!(
            ".__MX_GENERIC_DOC__(kind={kind:?}, generic={generic:?}, class=\"A\", export=true, \
             dispatch={dispatch:?}, no_dots={no_dots})\n"
        );
        let output = resolve_generic_doc_markers(marker, &[]);
        let lines: Vec<&str> = output.lines().collect();
        let at = lines
            .iter()
            .position(|line| *line == format!("#' @usage {usage}"))
            .unwrap_or_else(|| panic!("no usage {usage:?} in:\n{output}"));
        assert!(lines[at + 1].starts_with("#' @param "), "{output}");
    }
}

#[test]
fn test_resolve_generic_doc_markers_s4() {
    let input = concat!(
        r#".__MX_GENERIC_DOC__(kind="S4", generic="s4_compute", class="S4Counter", export=true)"#,
        "\n",
        "if (!methods::isGeneric(\"s4_compute\")) methods::setGeneric(\"s4_compute\", function(x, ...) standardGeneric(\"s4_compute\"))\n",
    );
    let output = resolve_generic_doc_markers(input.to_string(), &[]);
    assert!(!output.contains(".__MX_GENERIC_DOC__"));
    assert!(output.contains("#' @name s4_compute"));
    assert!(output.contains("an S4 generic"));
    assert!(output.contains("\\link{S4Counter}"));
    // S4 export uses @exportMethod
    assert!(output.contains("#' @exportMethod s4_compute"));
    // setGeneric guard must survive
    assert!(output.contains("if (!methods::isGeneric(\"s4_compute\")"));
}

#[test]
fn s7_generic_pages_require_a_package_owned_binding() {
    for generic in ["[", "[[", "$", "%custom%"] {
        let input = format!(
            ".__MX_GENERIC_DOC__(kind=\"S7\", generic=\"{generic}\", class=\"Foo\", export=true, dispatch=\"x\", no_dots=false)\n"
        );
        let output = resolve_generic_doc_markers(input, &[]);
        assert!(
            output.contains(&format!(
                "#' @eval if (!base::exists(\"{generic}\", inherits = FALSE)) \"@noRd\""
            )),
            "{output}"
        );
        assert!(!output.contains("@rawNamespace"), "{output}");
        assert!(
            output.contains(&format!("#' @name {generic}\n")),
            "{output}"
        );
        assert!(
            output.contains(&format!("#' The `{generic}` generic\n")),
            "{output}"
        );
    }
    let output = resolve_generic_doc_markers(
        r#".__MX_GENERIC_DOC__(kind="S7", generic="get", class="Foo", export=true, dispatch="x", no_dots=false)"#
            .to_string(),
        &[],
    );
    assert!(!output.contains("@rawNamespace"), "{output}");
    assert!(output.contains("#' The `get()` generic\n"), "{output}");
}

#[test]
fn s3_generic_help_links_shared_methods_once_and_preserves_authored_aliases() {
    let owned = |name: &str, class: &str| {
        format!(r#".__MX_GENERIC_DOC__(kind="S3", generic="{name}", class="{class}", export=true)"#)
    };
    let mut markers = vec![
        owned("shared", "B"),
        owned("shared", "A"),
        owned("shared", "B"),
    ];
    markers.extend(
        [
            "authored",
            "other",
            "continued",
            "implicit",
            "hidden",
            "mixed",
            "generated",
        ]
        .map(|name| owned(name, "A")),
    );
    markers.push("#' A Rust-authored topic\n#' @aliases generated\nNULL".to_string());
    markers.push(
        r#".__MX_GENERIC_DOC__(kind="S7", generic="mixed", class="Seven", export=true)"#
            .to_string(),
    );
    let topics = hand_written(
        "R/topics.R",
        "\
#' Our chosen title
#' @name authored
#' @aliases other
#'   continued
NULL
#' Our function
implicit <- function(x) x
#' No generated help here
#' @name hidden
#' @noRd
NULL",
    );
    let result = resolve_generic_doc_markers(markers.join("\n"), &[topics]);
    assert!(!result.contains(".__MX_GENERIC_DOC__"));
    assert_eq!(result.matches("#' @name shared\n").count(), 1);
    assert_eq!(result.matches(r"\link[=shared.A]{A}").count(), 1);
    assert_eq!(result.matches(r"\link[=shared.B]{B}").count(), 1);
    assert!(result.contains("is an S3 generic"));
    assert!(!result.contains("@rawNamespace export(shared)"));
    for name in ["authored", "other", "continued", "implicit", "generated"] {
        assert!(!result.contains(&format!("#' @name {name}\n")), "{result}");
    }
    assert!(result.contains("#' @name hidden\n"));
    assert_eq!(result.matches("#' @name mixed\n").count(), 1);
    assert!(result.contains("mixed()` is an S7 generic"));
    assert!(result.contains(r#"if (!base::exists("mixed", inherits = FALSE)) "@noRd""#));
    assert!(!result.contains("@rawNamespace export(mixed)"));
    assert!(!result.contains(r#"base::exists("shared""#));
}

#[test]
fn test_is_syntactic_r_name_matches_r() {
    for name in ["get", "var", ".hidden", "s7_trait_Ops_value", "a.b_c1"] {
        assert!(is_syntactic_r_name(name), "{name}");
    }
    for name in [
        "[", "[[", "$", "%custom%", "Foo_[[", "if", "NA", ".1x", "1a", "_a", "",
    ] {
        assert!(!is_syntactic_r_name(name), "{name}");
    }
    assert_eq!(r_namespace_name(r#"a"b\c"#), r#""a\"b\\c""#);
}

// endregion

// region: duplicate wrapper-definition detection (#991)

/// Build an accessor-producer map the way `write_r_wrappers_to_file` does,
/// from synthetic sidecar + class registries, for unit testing.
fn accessor_map(
    sidecar: &[SidecarPropEntry],
    classes: &[ClassNameEntry],
) -> std::collections::HashMap<String, String> {
    let class_index: std::collections::HashMap<&str, &ClassNameEntry> =
        classes.iter().map(|e| (e.rust_type, e)).collect();
    sidecar_accessor_names(sidecar, &class_index)
}

#[test]
fn parse_top_level_fn_def_name_accepts_bare_def() {
    assert_eq!(
        parse_top_level_fn_def_name("Foo_get_value <- function(x) .Call(C, x)"),
        Some("Foo_get_value")
    );
    // Dotted/internal helper names are valid R identifiers.
    assert_eq!(
        parse_top_level_fn_def_name(".miniextendr_raise_condition <- function(.val) {"),
        Some(".miniextendr_raise_condition")
    );
}

#[test]
fn parse_top_level_fn_def_name_accepts_backticked_def() {
    // Non-syntactic S3 method names are emitted backtick-quoted (#1475);
    // the scan sees the bare name so two `[.foo` definitions still collide.
    assert_eq!(
        parse_top_level_fn_def_name("`[.mx_bag` <- function(x, i, ...) {"),
        Some("[.mx_bag")
    );
    assert_eq!(
        parse_top_level_fn_def_name("`$.mx_bag` <- function(x, name) {"),
        Some("$.mx_bag")
    );
    // Unterminated or empty quoting is not a definition we own.
    assert_eq!(parse_top_level_fn_def_name("`[.foo <- function() {}"), None);
    assert_eq!(parse_top_level_fn_def_name("`` <- function() {}"), None);
}

#[test]
fn detect_duplicate_wrapper_defs_sees_through_backticks() {
    let content = "`[.foo` <- function(x, i) 1\n`[.foo` <- function(x, i) 2\n";
    let err = detect_duplicate_wrapper_defs(content, &std::collections::HashMap::new())
        .expect_err("duplicate backticked definition must be reported");
    assert!(err.contains("`[.foo`"), "{err}");
}

#[test]
fn has_page_assignment_tag_recognises_rdname_describein_and_name() {
    assert!(has_page_assignment_tag(
        "#' @rdname topic\nf <- function() 1"
    ));
    assert!(has_page_assignment_tag(
        "#' @describeIn topic Short text\n#' wrapped\nf <- function() 1"
    ));
    // `@name topic` documents `topic.Rd` in roxygen2.
    assert!(has_page_assignment_tag("#' @name topic\nf <- function() 1"));
    // A `@name` with no topic is malformed and does not count.
    assert!(!has_page_assignment_tag("#' @name\nf <- function() 1"));
    assert!(!has_page_assignment_tag(
        "#' @title T\n#' @export\nf <- function() 1"
    ));
    // Prefix-only matches do not count.
    assert!(!has_page_assignment_tag("#' @rdnamex\nf <- function() 1"));
}

// region: standalone-function pages (#1590)

fn resolve_pages(fragments: &[(&str, Option<&str>)]) -> Vec<String> {
    let fragments: Vec<StandaloneFragment<'_>> = fragments
        .iter()
        .map(|(content, stem)| StandaloneFragment {
            content,
            stem: stem.map(str::to_string),
        })
        .collect();
    resolve_standalone_pages(&fragments)
}

/// A generated `@param` line as the macro emits it.
fn filler(param: &str) -> String {
    format!("#' {PARAM_FILLER_MARKER}@param {param} (no documentation available)")
}

fn filler_resolved(param: &str) -> String {
    format!("#' @param {param} (no documentation available)")
}

/// The `.Rd` topic each fragment lands on, as `resolve_standalone_pages`
/// reads it.
fn page_topics(fragments: &[(&str, Option<&str>)]) -> Vec<Option<String>> {
    fragments
        .iter()
        .map(|(content, stem)| {
            standalone_page(&StandaloneFragment {
                content,
                stem: stem.map(str::to_string),
            })
            .page
        })
        .collect()
}

/// Two free functions of one source file document a page each (#1289):
/// no file-stem `@rdname` is injected, and each keeps the generated lines
/// of the arguments it leaves undocumented, even an argument the other
/// function documents.
#[test]
fn free_functions_of_one_file_get_a_page_each() {
    let scale = format!(
        "#' @title stem_scale\n#' @param values Numbers.\n{}\n#' @export\nstem_scale <- function(values, factor) 1",
        filler("factor")
    );
    let floor = format!(
        "#' @title stem_floor\n{}\n{}\n#' @export\nstem_floor <- function(values, floor) 1",
        filler("values"),
        filler("floor")
    );
    let fragments = [
        (scale.as_str(), Some("stem_docs")),
        (&floor, Some("stem_docs")),
    ];
    assert_eq!(
        page_topics(&fragments),
        [
            Some("stem_scale".to_string()),
            Some("stem_floor".to_string())
        ]
    );
    let out = resolve_pages(&fragments);
    for page in &out {
        assert!(!page.contains("@rdname"), "{page}");
        assert!(!page.contains(PARAM_FILLER_MARKER), "{page}");
        assert!(!page.contains("@order"), "own page, no order: {page}");
    }
    assert!(out[0].contains(&filler_resolved("factor")), "{}", out[0]);
    assert!(out[1].contains(&filler_resolved("values")), "{}", out[1]);
    assert!(out[1].contains(&filler_resolved("floor")), "{}", out[1]);
}

/// Grouping is opt-in through an explicit `@rdname <file stem>`. On that
/// page a filler survives only for an argument no function on the page
/// documents: roxygen2 keeps the later `@param` of a name, so a filler
/// would replace the real description another block wrote. The blocks are
/// the file's own page, so none of them gets `@order NaN`.
#[test]
fn explicit_stem_page_keeps_fillers_only_for_undocumented_arguments() {
    let first = format!(
        "#' @name stem_docs\n#' @rdname stem_docs\n#' @param values Numbers.\n{}\n#' @export\nstem_scale <- function(values, factor) 1",
        filler("factor")
    );
    let second = format!(
        "#' @rdname stem_docs\n#' @param offset Amount.\n{}\n#' @export\nstem_shift <- function(values, offset) 1",
        filler("values")
    );
    let third = format!(
        "#' @title stem_floor\n#' @rdname stem_docs\n{}\n{}\n#' @export\nstem_floor <- function(values, floor) 1",
        filler("values"),
        filler("floor")
    );
    let fragments = [
        (first.as_str(), Some("stem_docs")),
        (&second, Some("stem_docs")),
        (&third, Some("stem_docs")),
    ];
    assert!(
        page_topics(&fragments)
            .iter()
            .all(|page| page.as_deref() == Some("stem_docs"))
    );
    let out = resolve_pages(&fragments);
    for page in &out {
        assert!(!page.contains(PARAM_FILLER_MARKER), "{page}");
        assert!(!page.contains("@order"), "own page, no order: {page}");
        assert_eq!(page.matches("#' @rdname").count(), 1, "{page}");
    }
    assert!(out[0].contains(&filler_resolved("factor")), "{}", out[0]);
    assert!(!out[1].contains("@param values"), "{}", out[1]);
    assert!(!out[2].contains("@param values"), "{}", out[2]);
    assert!(out[2].contains(&filler_resolved("floor")), "{}", out[2]);
}

/// The case that made a merged `.Rd` reach 3.7 MB and stall
/// `R CMD INSTALL` (#1289): functions of one file with their own `@title`,
/// the first defining a section the others `@inheritSection`. Each
/// function keeps its own page, so the inheritance names another page
/// instead of the merged page itself.
#[test]
fn titled_blocks_inheriting_a_section_keep_separate_pages() {
    let first = "#' @title First setter\n#' @section Shared rules:\n#' Values are checked.\n#' @param x A value.\n#' @export\nfirst_setter <- function(x) 1";
    let second = "#' @title Second setter\n#' @inheritSection first_setter Shared rules\n#' @param x A value.\n#' @export\nsecond_setter <- function(x) 1";
    let third = "#' @title Third setter\n#' @inheritSection first_setter Shared rules\n#' @param x A value.\n#' @export\nthird_setter <- function(x) 1";
    let fragments = [
        (first, Some("setters")),
        (second, Some("setters")),
        (third, Some("setters")),
    ];
    assert_eq!(
        page_topics(&fragments),
        ["first_setter", "second_setter", "third_setter"].map(|t| Some(t.to_string()))
    );
    // Nothing to resolve: the blocks are written as the macro emitted them.
    assert_eq!(resolve_pages(&fragments), [first, second, third]);
}

/// A roxygen block that picks no page and has no `@title` gets the
/// function name as its title, so roxygen2 renders its page; `lib.rs`
/// functions (no stem) too. A block with no roxygen line, or `@noRd`,
/// renders no page and gets none.
#[test]
fn untitled_own_page_blocks_get_the_function_name_as_title() {
    let bare = "#' @export\nbare_fn <- function() 1";
    let internal = "#' @keywords internal\ninternal_fn <- function() 1";
    let undocumented = "plain_fn <- function() 1";
    let no_rd = "#' @noRd\nhidden <- function() 1";
    let out = resolve_pages(&[
        (bare, Some("helpers")),
        (internal, None),
        (undocumented, Some("helpers")),
        (no_rd, Some("helpers")),
    ]);
    assert_eq!(
        out[0],
        "#' @title bare_fn\n#' @export\nbare_fn <- function() 1"
    );
    assert_eq!(
        out[1],
        "#' @title internal_fn\n#' @keywords internal\ninternal_fn <- function() 1"
    );
    assert_eq!(out[2], undocumented);
    assert_eq!(out[3], no_rd);
}

/// A grouped `@param lower,upper` documents both names.
#[test]
fn grouped_param_names_count_as_documented() {
    let a = "#' @rdname bounds\n#' @param lower,upper Bounds.\n#' @export\nf <- function(lower, upper) 1";
    let b = format!(
        "#' @rdname bounds\n{}\n{}\n#' @export\ng <- function(lower, upper) 1",
        filler("lower"),
        filler("upper")
    );
    let out = resolve_pages(&[(a, Some("bounds")), (&b, Some("bounds"))]);
    assert!(!out[1].contains("@param"), "{}", out[1]);
}

/// A block that joins a topic defined elsewhere drops its fillers (that
/// topic's block documents the arguments) and sorts after the topic's own
/// block, whatever the R file order. `@rdname` naming the function itself
/// or its own `@name` is its own page.
#[test]
fn author_topic_blocks_drop_fillers_and_sort_last() {
    let joined = format!(
        "#' @title range_width\n#' @rdname range_summaries\n{}\n#' @export\nrange_width <- function(values) 1",
        filler("values")
    );
    let own_fn = format!(
        "#' @title mx_bag_sum\n#' @rdname mx_bag_sum\n{}\n#' @export\nmx_bag_sum <- function(x) 1",
        filler("x")
    );
    let own_name = format!(
        "#' @name bag_topic\n#' @rdname bag_topic\n#' @title Bags\n{}\nbag_len <- function(x) 1",
        filler("x")
    );
    let ordered = "#' @rdname range_summaries\n#' @order 3\nrange_mid <- function(values) 1";
    let out = resolve_pages(&[
        (&joined, Some("shared_param_docs")),
        (&own_fn, Some("s3_nonsyntactic_tests")),
        (&own_name, Some("bags")),
        (ordered, Some("shared_param_docs")),
    ]);
    assert!(!out[0].contains("@param"), "{}", out[0]);
    assert!(
        out[0].contains("#' @order NaN\n#' @export"),
        "order inserted at a tag boundary: {}",
        out[0]
    );
    for own in &out[1..3] {
        assert!(own.contains(&filler_resolved("x")), "{own}");
        assert!(!own.contains("@order"), "{own}");
    }
    // The author's own `@order` is kept, not doubled.
    assert_eq!(out[3].matches("@order").count(), 1, "{}", out[3]);
    assert!(out[3].contains("#' @order 3"), "{}", out[3]);
}

/// `@describeIn` always joins another topic; an `@noRd` block has no page
/// and keeps no fillers; `lib.rs` functions (no stem) keep theirs.
#[test]
fn describe_in_no_rd_and_stemless_blocks() {
    let described = "#' @describeIn range_summaries Midpoint.\n#' wrapped\nrange_midpoint <- function(values) 1";
    let no_rd = format!("{}\n#' @noRd\nhidden <- function(x) 1", filler("x"));
    let stemless = format!(
        "#' @title top\n{}\n#' @export\ntop <- function(x) 1",
        filler("x")
    );
    let out = resolve_pages(&[
        (described, Some("shared_param_docs")),
        (&no_rd, Some("shared_param_docs")),
        (&stemless, None),
    ]);
    assert_eq!(
        out[0],
        "#' @describeIn range_summaries Midpoint.\n#' wrapped\n#' @order NaN\nrange_midpoint <- function(values) 1"
    );
    assert_eq!(out[1], "#' @noRd\nhidden <- function(x) 1");
    assert!(out[2].contains(&filler_resolved("x")), "{}", out[2]);
    assert!(!out[2].contains("@rdname"), "{}", out[2]);
}

// endregion

#[test]
fn sort_wrapper_entries_is_priority_then_file_then_line() {
    fn entry(
        priority: RWrapperPriority,
        source_file: &'static str,
        source_line: u32,
        content: &'static str,
    ) -> WrapperFragment {
        WrapperFragment {
            priority,
            content: std::borrow::Cow::Borrowed(content),
            source_file,
            source_line,
        }
    }
    let mut entries = vec![
        entry(RWrapperPriority::Function, "b.rs", 10, "b10"),
        entry(RWrapperPriority::Function, "a.rs", 30, "a30"),
        entry(RWrapperPriority::Class, "z.rs", 1, "class"),
        entry(RWrapperPriority::Function, "a.rs", 5, "a5"),
        entry(RWrapperPriority::Function, "a.rs", 5, "a5-second"),
    ];
    sort_wrapper_entries(&mut entries);
    let order: Vec<&str> = entries.iter().map(|e| e.content.as_ref()).collect();
    // Classes first; then functions in file order, then source order; the
    // two entries at the same file:line keep their registration order.
    assert_eq!(order, ["class", "a5", "a5-second", "a30", "b10"]);
}

#[test]
fn parse_top_level_fn_def_name_accepts_quoted_operators() {
    for name in [
        "[.Foo", "[[.Foo", "$.Foo", "==.Foo", "+.Foo", "[<-.Foo", r"a\`b\\c",
    ] {
        let line = format!("`{name}` <- function(x, ...) {{}}");
        assert_eq!(parse_top_level_fn_def_name(&line), Some(name));
    }
    for line in [
        "`obj`$method <- function() {}",
        "`obj`[[1]] <- function() {}",
        "`unclosed <- function() {}",
        "`value` <- 1L",
    ] {
        assert_eq!(parse_top_level_fn_def_name(line), None);
    }
}

#[test]
fn parse_top_level_fn_def_name_reads_escaped_backslashes() {
    // `naming::r_def_name` (miniextendr-macros) writes `a\b` as `` `a\\b` ``
    // and `trail\` as `` `trail\\` ``: R reads backslash escapes inside
    // backticks. The scan returns that escaped spelling, and the doubled
    // backslash before the closing backtick must not hide it.
    for (line, name) in [
        (r"`a\\b` <- function(x) {}", r"a\\b"),
        (r"`trail\\` <- function(x) {}", r"trail\\"),
        (r"`x\\\`y` <- function(x) {}", r"x\\\`y"),
    ] {
        assert_eq!(parse_top_level_fn_def_name(line), Some(name), "{line}");
    }
    // The pre-escaping spelling of `trail\` never closed its backtick.
    assert_eq!(
        parse_top_level_fn_def_name(r"`trail\` <- function(x) {}"),
        None
    );
    let map = std::collections::HashMap::new();
    let twice = "`a\\\\b` <- function() 1\n`a\\\\b` <- function() 2\n";
    assert!(detect_duplicate_wrapper_defs(twice, &map).is_err());
}

#[test]
fn detect_duplicate_quoted_operator_defs() {
    let map = std::collections::HashMap::new();
    let content = "`[.Foo` <- function(x, ...) {}\n`[.Foo` <- function(x, ...) {}\n";
    let err = detect_duplicate_wrapper_defs(content, &map).unwrap_err();
    assert!(err.contains("`[.Foo` is defined more than once"), "{err}");
    let mixed = "foo <- function() {}\n`foo` <- function() {}\n";
    assert!(detect_duplicate_wrapper_defs(mixed, &map).is_err());
    let distinct = "`[.Foo` <- function(x, ...) {}\n`[[.Foo` <- function(x, ...) {}\n";
    assert!(detect_duplicate_wrapper_defs(distinct, &map).is_ok());
}

#[test]
fn parse_top_level_fn_def_name_rejects_non_defs() {
    // Indented closures (R6 methods, S7 getters) are not top-level wrappers.
    assert_eq!(
        parse_top_level_fn_def_name("    get_value = function(self) self$x"),
        None
    );
    // S7::method(...) <- function : LHS is a call, not a bare ident.
    assert_eq!(
        parse_top_level_fn_def_name("S7::method(get_value, Shape) <- function(x) .Call(C, x)"),
        None
    );
    // `$`-assignment target is not a bare ident.
    assert_eq!(
        parse_top_level_fn_def_name("obj$method <- function() {}"),
        None
    );
    // Not a function definition at all.
    assert_eq!(parse_top_level_fn_def_name("x <- 1L"), None);
    // Comment / arbitrary line.
    assert_eq!(parse_top_level_fn_def_name("# a comment"), None);
}

/// The preamble ships in every package's `R/` and source tarball, where a
/// bare `#1548` reads as that package's own issue, so its R text cites
/// none (#1832). The citations live in the Rust comments around it.
#[test]
fn preamble_cites_no_issue_numbers() {
    let binding = format_conversion_error_class_binding(&["pkg_error"]);
    for (name, text) in [
        ("WRAPPERS_PREAMBLE_HEADER", WRAPPERS_PREAMBLE_HEADER),
        ("RAISE_CONDITION_HELPER_FN", RAISE_CONDITION_HELPER_FN),
        (
            "WRAPPER_RAISE_CONDITION_HELPER_FN",
            WRAPPER_RAISE_CONDITION_HELPER_FN,
        ),
        ("MARKED_HELPER", MARKED_HELPER),
        ("VALUE_HELPER", VALUE_HELPER),
        ("CALLER_CALL_HELPER", CALLER_CALL_HELPER),
        ("FRAME_CALL_HELPER", FRAME_CALL_HELPER),
        ("FIELD_READ_HELPERS", FIELD_READ_HELPERS),
        ("ENV_METHOD_HELPER", ENV_METHOD_HELPER),
        ("ARG_ERROR_HELPER", ARG_ERROR_HELPER),
        ("DOTS_CHECK_HELPER", DOTS_CHECK_HELPER),
        ("MATCH_ARG_SEVERAL_HELPER", MATCH_ARG_SEVERAL_HELPER),
        ("MATCH_ARG_HELPER", MATCH_ARG_HELPER),
        ("the conversion_error_class binding", binding.as_str()),
    ] {
        for line in text.lines() {
            let cites = line
                .as_bytes()
                .windows(2)
                .any(|w| w[0] == b'#' && w[1].is_ascii_digit());
            assert!(!cites, "{name} cites an issue number: {line}");
        }
    }
}

/// The preamble's caller-call helper (#1613) takes the wrapper's `.call`
/// as an argument defaulting to `NULL` (an S3 method calls it without
/// one) and `own`, which a `call_arg` wrapper sets so that a frame no
/// closure owns gives its own call, not its caller's (#1834). It is the
/// only top-level definition in its block, so the duplicate-name scan
/// sees it once.
#[test]
fn caller_call_helper_takes_the_call_formal() {
    let defs: Vec<&str> = CALLER_CALL_HELPER
        .lines()
        .filter_map(parse_top_level_fn_def_name)
        .collect();
    assert_eq!(defs, [".miniextendr_caller_call"]);
    assert!(
        CALLER_CALL_HELPER
            .contains(".miniextendr_caller_call <- function(call = NULL, own = FALSE) {")
    );
    // `own` skips the caller lookup.
    assert!(CALLER_CALL_HELPER.contains("  if (!own) {\n    parent <- sys.parent(2L)"));
    // The fallback call leaves the plumbing formal out.
    assert!(CALLER_CALL_HELPER.contains("call$.call <- NULL"));
    // Every call it returns is the call as written (`sys.call()`), never
    // a matched one.
    assert!(!CALLER_CALL_HELPER.contains("match.call"));
    assert!(CALLER_CALL_HELPER.ends_with("}\n"));
}

/// The preamble's frame-call helper (#1851) binds the bare
/// `frame_call_helper_fn!()` expression, the same text the raise helper
/// inlines for its base-namespace copy, and `.miniextendr_arg_error`
/// resolves a frame with it before raising.
#[test]
fn frame_call_helper_is_shared_by_the_raise_helper_and_the_checks() {
    let fn_text = frame_call_helper_fn!();
    let defs: Vec<&str> = FRAME_CALL_HELPER
        .lines()
        .filter_map(parse_top_level_fn_def_name)
        .collect();
    assert_eq!(defs, [".miniextendr_frame_call"]);
    assert!(FRAME_CALL_HELPER.ends_with(&format!(".miniextendr_frame_call <- {fn_text}\n")));
    assert!(RAISE_CONDITION_HELPER_FN.contains(&format!(
        "if (is.environment(.call)) .call <- ({fn_text})(.call)\n"
    )));
    assert!(
        WRAPPER_RAISE_CONDITION_HELPER_FN
            .contains("if (is.environment(.call)) .call <- .miniextendr_frame_call(.call)\n")
    );
    assert!(!WRAPPER_RAISE_CONDITION_HELPER_FN.contains(fn_text));
    // No comment inside the shared text: it is inlined into the raise
    // helper, whose own comments sit outside it.
    assert!(!fn_text.contains('#'));
    // The generic's call replaces the method's; a replacement generic's
    // call is the assignment, with the value as the symbol `value`.
    assert!(fn_text.contains("generic <- env[[\".Generic\"]]"));
    assert!(fn_text.contains("call(\"<-\", call, quote(value))"));
    assert!(
        ARG_ERROR_HELPER
            .contains("  if (is.environment(call)) call <- .miniextendr_frame_call(call)\n")
    );
}

/// R dispatches classed indices and restores the original condition call.
#[test]
fn field_helpers_keep_classed_indices_and_conditions() {
    let defs: Vec<_> = FIELD_READ_HELPERS
        .lines()
        .filter_map(parse_top_level_fn_def_name)
        .collect();
    assert_eq!(
        defs,
        [".miniextendr_field_object", ".miniextendr_field_value"]
    );
    assert!(FIELD_READ_HELPERS.contains("is.numeric(i)"));
    assert!(FIELD_READ_HELPERS.contains("k <- trunc(i)"));
    assert!(FIELD_READ_HELPERS.contains("return(fields[[k]])"));
    assert!(FIELD_READ_HELPERS.contains("class = .val$class, call = .miniextendr_frame_call(env)"));
}

/// The preamble's class binding (#1591): the crate classes as an R
/// character vector, escaped, or `NULL` when the crate sets none. It is a
/// plain assignment, not a function definition, so the duplicate-name
/// scan skips it.
#[test]
fn conversion_error_class_binding_quotes_or_nulls() {
    let last_line = |classes: &[&str]| {
        format_conversion_error_class_binding(classes)
            .lines()
            .last()
            .unwrap()
            .to_string()
    };
    assert_eq!(
        last_line(&[]),
        ".miniextendr_conversion_error_class <- NULL"
    );
    assert_eq!(
        last_line(&["pkg_error_argument", "pkg_error"]),
        ".miniextendr_conversion_error_class <- c(\"pkg_error_argument\", \"pkg_error\")"
    );
    assert_eq!(
        last_line(&["a\"b\\c"]),
        ".miniextendr_conversion_error_class <- c(\"a\\\"b\\\\c\")"
    );
    let binding = format_conversion_error_class_binding(&["pkg_error"]);
    assert!(
        binding
            .lines()
            .all(|l| parse_top_level_fn_def_name(l).is_none())
    );
}

/// The raise helper resolves `arg_error!`'s class marker (#1740) against
/// the binding the preamble defines under the same name, and only inside
/// the `if`, so the base-namespace copy that signals deferred conditions
/// never needs the binding.
#[test]
fn raise_helper_resolves_the_conversion_class_marker() {
    let marker = crate::condition::CONVERSION_ERROR_CLASS_MARKER;
    assert_eq!(
        format!("{marker} <- NULL"),
        format_conversion_error_class_binding(&[])
            .lines()
            .last()
            .unwrap()
    );
    let lookup = format!(".at <- match(\"{marker}\", .class)");
    let resolve = format!("get0(\"{marker}\", ifnotfound = NULL)");
    let at = RAISE_CONDITION_HELPER_FN
        .find(&lookup)
        .expect("marker lookup");
    let at_resolve = RAISE_CONDITION_HELPER_FN
        .find(&resolve)
        .expect("resolution");
    let at_switch = RAISE_CONDITION_HELPER_FN.find("switch(.val$kind").unwrap();
    assert!(at < at_resolve && at_resolve < at_switch);
    // The bare binding name appears only as a string (no direct lookup).
    assert_eq!(
        RAISE_CONDITION_HELPER_FN.matches(marker).count(),
        RAISE_CONDITION_HELPER_FN
            .matches(&format!("\"{marker}\""))
            .count()
    );
}

/// A `match_arg` check as the macro writes it, for `splice_match_arg_entry`.
const ALIASES_CHECK: &str = "f <- function(mode = .__MX_MATCH_ARG_CHOICES_C_f.mode.) {\n  \
        mode <- .miniextendr_match_arg(mode, .__MX_MATCH_ARG_CHOICES_C_f.mode., \"mode\", \
        .__MX_MATCH_ARG_ALIASES_C_f.mode.)\n}";

fn aliases_entry(
    choices: &'static [&'static str],
    aliases: &'static [MatchArgAlias],
) -> MatchArgChoicesEntry {
    MatchArgChoicesEntry {
        placeholder: ".__MX_MATCH_ARG_CHOICES_C_f.mode.",
        choices,
        choice_docs: &[],
        preferred_default: "",
        aliases_placeholder: ".__MX_MATCH_ARG_ALIASES_C_f.mode.",
        aliases,
    }
}

#[test]
fn choice_docs_follow_the_formal_and_preserve_undocumented_choices() {
    let entry = MatchArgChoicesEntry {
        preferred_default: r#"a\"b"#,
        choice_docs: &[
            ("before", "Line one.\nLine two."),
            ("a\"b", "50% {off} @home"),
        ],
        ..aliases_entry(&["before", "a\"b", "after"], &[])
    };
    assert_eq!(
        match_arg_param_doc(&entry, true, ", or NULL"),
        r#"One or more of the following, or NULL. \itemize{\item \verb{"a\\"b"} 50\verb{\%} \{off\} @@home \item \verb{"before"} Line one. Line two. \item \verb{"after"}}"#,
    );
}

#[test]
fn choices_without_docs_keep_the_compact_sentence() {
    let plain = aliases_entry(&["red", "gray"], &[]);
    assert_eq!(
        match_arg_param_doc(&plain, false, ""),
        r#"One of "red", "gray"."#
    );
    let special = aliases_entry(&["a%", "{b}"], &[]);
    assert_eq!(
        match_arg_param_doc(&special, true, ""),
        r#"One or more of \verb{"a\%", "\{b\}"}."#,
    );
}

/// A type without aliases gets the check it had before aliases existed;
/// one with aliases gets the `aliases =` argument, after the others
/// (#1843), then the clause naming the listed ones (#2148), which a type
/// whose aliases are all unlisted does without.
#[test]
fn splice_match_arg_entry_writes_the_aliases_argument() {
    assert_eq!(
        splice_match_arg_entry(ALIASES_CHECK, &aliases_entry(&["red", "gray"], &[])),
        "f <- function(mode = c(\"red\", \"gray\")) {\n  \
             mode <- .miniextendr_match_arg(mode, c(\"red\", \"gray\"), \"mode\")\n}"
    );
    assert_eq!(
        splice_match_arg_entry(
            ALIASES_CHECK,
            &aliases_entry(&["red", "gray"], {
                const LISTED: &[MatchArgAlias] = &[
                    MatchArgAlias::new("grey", "gray"),
                    MatchArgAlias::new("rouge", "red"),
                ];
                LISTED
            })
        ),
        "f <- function(mode = c(\"red\", \"gray\")) {\n  \
             mode <- .miniextendr_match_arg(mode, c(\"red\", \"gray\"), \"mode\", \
             aliases = base::c(\"grey\" = \"gray\", \"rouge\" = \"red\"), \
             listed = \" (or \\\"rouge\\\" for \\\"red\\\", \\\"grey\\\" for \\\"gray\\\")\")\n}"
    );
    assert_eq!(
        splice_match_arg_entry(
            ALIASES_CHECK,
            &aliases_entry(&["red", "gray"], {
                const UNLISTED: &[MatchArgAlias] = &[MatchArgAlias::unlisted("grey", "gray")];
                UNLISTED
            })
        ),
        "f <- function(mode = c(\"red\", \"gray\")) {\n  \
             mode <- .miniextendr_match_arg(mode, c(\"red\", \"gray\"), \"mode\", \
             aliases = base::c(\"grey\" = \"gray\"))\n}"
    );
    // With a call argument before it, as under `call = caller`.
    let caller = ALIASES_CHECK.replace("\"mode\", .__MX", "\"mode\", .mx_call, .__MX");
    assert!(
        splice_match_arg_entry(&caller, &aliases_entry(&["red", "gray"], &[]))
            .contains("c(\"red\", \"gray\"), \"mode\", .mx_call)\n")
    );
}

/// Aliases and choices are escaped for an R string literal, and so is
/// the clause, which quotes them as the R check quotes the choices.
#[test]
fn match_arg_aliases_arg_escapes() {
    assert_eq!(match_arg_aliases_arg(&["a"], &[], "p"), "");
    assert_eq!(
        match_arg_aliases_arg(
            &["say \"hi\"", r"c:\path"],
            &[
                MatchArgAlias::unlisted("hello", "say \"hi\""),
                MatchArgAlias::new(r"d:\", r"c:\path")
            ],
            "p"
        ),
        r#", aliases = base::c("hello" = "say \"hi\"", "d:\\" = "c:\\path"), listed = " (or \"d:\\\" for \"c:\\path\")""#
    );
}

/// The wrappers writer refuses the aliases of a hand-written impl that the
/// derive refuses at compile time, naming the placeholder, every problem
/// at once.
#[test]
fn match_arg_aliases_arg_refuses_bad_aliases() {
    let refused = |aliases: &'static [MatchArgAlias]| {
        std::panic::catch_unwind(|| {
            match_arg_aliases_arg(&["red", "gray", "green"], aliases, ".__MX_ALIASES_p__")
        })
        .expect_err("refused")
        .downcast::<String>()
        .map(|m| *m)
        .unwrap()
    };
    const BAD: &[MatchArgAlias] = &[
        MatchArgAlias::new("", "red"),
        MatchArgAlias::new("NA", "red"),
        MatchArgAlias::new("red", "gray"),
        MatchArgAlias::new("grey", "gray"),
        MatchArgAlias::unlisted("grey", "gray"),
        MatchArgAlias::new("blue", "navy"),
        MatchArgAlias::new("gr", "green"),
    ];
    let message = refused(BAD);
    assert!(message.contains(".__MX_ALIASES_p__"), "{message}");
    for problem in [
        "an alias can't be empty",
        "alias \"NA\" would read as a missing value",
        "alias \"red\" is already a choice",
        "alias \"grey\" is given more than once",
        "alias \"blue\" names \"navy\", which is not a choice",
        "alias \"gr\" for \"green\" is a prefix of the choice \"gray\"",
    ] {
        assert!(message.contains(problem), "{problem:?} in {message}");
    }
    // A prefix of its own choice only is fine.
    assert_eq!(
        match_arg_aliases_arg(
            &["red", "gray"],
            &[MatchArgAlias::unlisted("gr", "gray")],
            "p"
        ),
        r#", aliases = base::c("gr" = "gray")"#
    );
}

/// The argument-check helpers define exactly the three preamble functions
/// and end on a closing brace.
#[test]
fn arg_check_helpers_define_the_three_functions() {
    let defs: Vec<&str> = ARG_CHECK_HELPERS
        .iter()
        .flat_map(|helper| helper.lines())
        .filter_map(parse_top_level_fn_def_name)
        .collect();
    assert_eq!(
        defs,
        [
            ".miniextendr_arg_error",
            ".miniextendr_match_arg_several",
            ".miniextendr_match_arg"
        ]
    );
    for helper in ARG_CHECK_HELPERS {
        assert!(helper.starts_with("# Internal helper"));
        assert!(helper.ends_with("}\n"));
    }
}

#[test]
fn detect_duplicate_clean_content_passes() {
    // A sidecar accessor and an unrelated S7 shortcut: distinct names, no clash.
    let content = concat!(
        "Shape_get_area <- function(x) .Call(C_get, x)\n",
        "Shape_set_area <- function(x, value) { .Call(C_set, x, value); invisible(x) }\n",
        "Shape_describe <- function(x, ...) .Call(C_describe, x)\n",
    );
    let map = accessor_map(
        &[SidecarPropEntry {
            rust_type: "Shape",
            field_name: "area",
            prop_doc: "",
            read_only: false,
        }],
        &[ClassNameEntry {
            rust_type: "Shape",
            r_class_name: "Shape",
            class_system: "s7",
            field_syntax: false,
            read_only_fields: false,
        }],
    );
    assert!(detect_duplicate_wrapper_defs(content, &map).is_ok());
}

/// A read-only S7 property (#2268) has a getter accessor and no setter one,
/// so only `<Class>_get_<field>` is a name the derive takes.
#[test]
fn read_only_sidecar_property_takes_no_setter_name() {
    let map = accessor_map(
        &[SidecarPropEntry {
            rust_type: "Shape",
            field_name: "area",
            prop_doc: "",
            read_only: true,
        }],
        &[ClassNameEntry {
            rust_type: "Shape",
            r_class_name: "Shape",
            class_system: "s7",
            field_syntax: false,
            read_only_fields: false,
        }],
    );
    assert!(map.contains_key("Shape_get_area"), "{map:?}");
    assert!(!map.contains_key("Shape_set_area"), "{map:?}");
}

#[test]
fn duplicate_field_methods_name_both_producers() {
    let names = std::collections::HashMap::new();
    for generic in ["$", "$<-", "[[", "[[<-"] {
        let field = format!(
            "# Generated from Rust impl Saved (fields.rs:10)\nmethods::setMethod(\"{generic}\", \"Record\", function(x, name) {{\n}}"
        );
        let other = format!(
            "# Generated from Rust impl Access for Saved (access.rs:20)\nmethods::setMethod(\"{generic}\", c(x = \"Record\"), function(x, name) {{\n}}"
        );
        for content in [format!("{field}\n{other}"), format!("{other}\n{field}")] {
            let error = detect_duplicate_wrapper_defs(&content, &names).unwrap_err();
            for label in [generic, "Record", "fields.rs:10", "access.rs:20"] {
                assert!(error.contains(label), "{error}");
            }
        }
        // A method for another class or for a different dispatch argument
        // does not overwrite the field method on x.
        for other in [
            other.replace("Record", "Other"),
            other.replace("c(x =", "c(value ="),
            other.replace("c(x = \"Record\")", "c(x = \"Record\", i = \"integer\")"),
        ] {
            assert!(detect_duplicate_wrapper_defs(&format!("{field}\n{other}"), &names).is_ok());
        }
    }
    let getters_only = "methods::setMethod(\"$\", \"Record\", function(x, name) {\n}\n\
                        methods::setMethod(\"$<-\", \"Record\", function(x, name, value) {\n}";
    assert!(detect_duplicate_wrapper_defs(getters_only, &names).is_ok());
    // An S3 replacement is a top-level function, detected by the existing scan.
    for generic in ["$<-", "[[<-"] {
        let setter = format!("`{generic}.Record` <- function(x, ...) {{\n}}");
        assert!(detect_duplicate_wrapper_defs(&format!("{setter}\n{setter}"), &names).is_err());
    }
}

#[test]
fn detect_duplicate_shortcut_vs_sidecar_accessor_fails() {
    // S7 method `get_area` emits `Shape_get_area`, colliding with the sidecar
    // accessor for field `area`. This is the core #991 case.
    let content = concat!(
        "Shape_get_area <- function(x) .Call(C_get, x)\n",
        "Shape_set_area <- function(x, value) { .Call(C_set, x, value); invisible(x) }\n",
        "Shape_get_area <- function(x, ...) .Call(C_method, x)\n",
    );
    let map = accessor_map(
        &[SidecarPropEntry {
            rust_type: "Shape",
            field_name: "area",
            prop_doc: "",
            read_only: false,
        }],
        &[ClassNameEntry {
            rust_type: "Shape",
            r_class_name: "Shape",
            class_system: "s7",
            field_syntax: false,
            read_only_fields: false,
        }],
    );
    let err = detect_duplicate_wrapper_defs(content, &map).unwrap_err();
    assert!(err.contains("Shape_get_area"), "msg: {err}");
    // Message must name the sidecar producer and the field.
    assert!(err.contains("sidecar field `area`"), "msg: {err}");
    assert!(err.contains("Shape"), "msg: {err}");
}

#[test]
fn detect_duplicate_honours_class_override_prefix() {
    // The impl block set `class = "Shape"` on Rust type `S7Shape`, so the
    // sidecar accessor is `Shape_get_area`, not `S7Shape_get_area`. The
    // collision must be attributed via the override prefix.
    let content = concat!(
        "Shape_get_area <- function(x) .Call(C_get, x)\n",
        "Shape_get_area <- function(x, ...) .Call(C_method, x)\n",
    );
    let map = accessor_map(
        &[SidecarPropEntry {
            rust_type: "S7Shape",
            field_name: "area",
            prop_doc: "",
            read_only: false,
        }],
        &[ClassNameEntry {
            rust_type: "S7Shape",
            r_class_name: "Shape",
            class_system: "s7",
            field_syntax: false,
            read_only_fields: false,
        }],
    );
    let err = detect_duplicate_wrapper_defs(content, &map).unwrap_err();
    assert!(err.contains("Shape_get_area"), "msg: {err}");
    assert!(err.contains("sidecar field `area`"), "msg: {err}");
}

#[test]
fn duplicate_class_and_function_bindings_fail_in_either_order() {
    for class in [
        "Widget <- new.env(parent = emptyenv())",
        "Widget <- R6::R6Class(\"Widget\")",
        "Widget <- S7::new_class(\"Widget\")",
        "`Widget` <- new.env(parent = emptyenv())",
    ] {
        let class = format!("# Generated from Rust impl `Widget` (lib.rs:10:6)\n{class}\n");
        let function = "# Generated from Rust fn `widget` (lib.rs:30:8)\n\
                            Widget <- function() .Call(C_widget)\n";
        for content in [format!("{class}{function}"), format!("{function}{class}")] {
            let error = detect_duplicate_wrapper_defs(&content, &std::collections::HashMap::new())
                .expect_err("a function must not replace a class or namespace object");
            assert!(error.contains("`Widget`"), "{error}");
            assert!(error.contains("class/namespace object"), "{error}");
            assert!(error.contains("r_name"), "{error}");
            assert!(
                error.contains("Rust impl `Widget` (lib.rs:10:6)"),
                "{error}"
            );
            assert!(error.contains("Rust fn `widget` (lib.rs:30:8)"), "{error}");
        }
    }
}

/// Two class objects of one name in the written file: the second would
/// drop the first one's methods (#1677, #1776).
#[test]
fn duplicate_class_objects_name_both_producers() {
    for class in [
        "Widget <- new.env(parent = emptyenv())",
        "Widget <- R6::R6Class(\"Widget\",",
        "Widget <- S7::new_class(\"Widget\",",
    ] {
        let content = format!(
            "# Generated from Rust impl `Widget` (lib.rs:10:6)\n{class}\n\
                 Widget$new <- function() .Call(C_new)\n\
                 # Generated from Rust impl `Widget` (lib.rs:40:6)\n{class}\n"
        );
        let error = detect_duplicate_wrapper_defs(&content, &std::collections::HashMap::new())
            .expect_err("a second class object drops the first one's methods");
        assert!(
            error.contains("class `Widget` is defined more than once"),
            "{error}"
        );
        assert!(error.contains("(lib.rs:10:6)"), "{error}");
        assert!(error.contains("(lib.rs:40:6)"), "{error}");
        assert!(error.contains("distinct `class = \"...\"`"), "{error}");
    }
}

#[test]
fn duplicate_scan_keeps_class_members_and_s4_constructors_separate() {
    let content = concat!(
        "Widget <- new.env(parent = emptyenv())\n",
        "Widget$new <- function() .Call(C_new)\n",
        "Widget$get <- function() .Call(C_get)\n",
        "methods::setClass(\"S4Widget\", slots = c(ptr = \"externalptr\"))\n",
        "S4Widget <- function() .Call(C_new_s4)\n",
        "R6Widget <- R6::R6Class(\"R6Widget\",\n",
        "  public = list(\n",
        "    initialize = function() {}\n",
        "  )\n",
        ")\n",
        "S7Widget <- S7::new_class(\"S7Widget\",\n",
        "  constructor = function() {}\n",
        ")\n",
        "if (!base::exists(\"shared\", mode = \"function\")) {\n",
        "  shared <- function(x, ...) UseMethod(\"shared\")\n",
        "}\n",
        "if (!base::exists(\"shared\", mode = \"function\")) {\n",
        "  shared <- function(x, ...) UseMethod(\"shared\")\n",
        "}\n",
    );
    assert!(detect_duplicate_wrapper_defs(content, &std::collections::HashMap::new()).is_ok());
}

#[test]
fn guarded_generics_cannot_collide_with_plain_bindings() {
    for generic in [
        concat!(
            "if (!base::exists(\"probe\", mode = \"function\")) {\n",
            "  probe <- function(x, ...) UseMethod(\"probe\")\n",
            "}\n",
        ),
        concat!(
            "if (!base::exists(\"probe\", mode = \"function\")) {\n",
            "  probe <- function(x, ...) base::UseMethod(\"probe\")\n",
            "}\n",
        ),
        concat!(
            "if (!exists(\"probe\", where = topenv(environment()), inherits = FALSE)) ",
            "methods::setGeneric(\"probe\", function(x, ...) standardGeneric(\"probe\"))\n",
        ),
        concat!(
            "if (!base::exists(\"probe\", mode = \"function\")) {\n",
            "  # No existing binding; define a plain package-local S7 generic.\n",
            "  probe <- S7::new_generic(\"probe\", \"x\", function(x, ...) S7::S7_dispatch())\n",
            "}\n",
        ),
        concat!(
            "if (!exists(\"probe\", mode = \"function\")) {\n",
            "  probe <- S7::new_generic(\"probe\", \"x\", function(x, ...) S7::S7_dispatch())\n",
            "}\n",
        ),
    ] {
        // The same generic may be emitted by many inherent/trait impls.
        let repeated = format!("{generic}{generic}");
        assert!(
            detect_duplicate_wrapper_defs(&repeated, &std::collections::HashMap::new()).is_ok(),
            "{repeated}"
        );
        let generic = format!("# Generated from Rust impl `Shape` (shape.rs:3:6)\n{generic}");
        for binding in [
            "# Generated from Rust fn `probe` (probe.rs:7:8)\n\
                 probe <- function(x) .Call(C_probe, x)\n",
            "# Generated from Rust impl `probe` (probe.rs:7:8)\n\
                 probe <- new.env(parent = emptyenv())\n",
        ] {
            // Classes precede free functions; trait impls follow them.
            for content in [format!("{generic}{binding}"), format!("{binding}{generic}")] {
                let error =
                    detect_duplicate_wrapper_defs(&content, &std::collections::HashMap::new())
                        .expect_err("a generated binding must not mask a generic");
                assert!(error.contains("`probe`"), "{error}");
                assert!(error.contains("guarded generic"), "{error}");
                assert!(error.contains("r_name"), "{error}");
                assert!(error.contains("`Shape` (shape.rs:3:6)"), "{error}");
                assert!(error.contains("`probe` (probe.rs:7:8)"), "{error}");
            }
        }
    }
}

#[test]
fn external_registration_and_a_local_generic_can_share_a_name() {
    let local = "if (!base::exists(\"probe\", mode = \"function\")) {\n  probe <- S7::new_generic(\"probe\", \"x\", function(x, ...) S7::S7_dispatch())\n}\n";
    let external = "S7::`method<-`(S7::new_external_generic(\"pkg\", \"probe\", \"x\"), Shape, value = function(x, ...) x)\n";
    for content in [format!("{local}{external}"), format!("{external}{local}")] {
        assert!(detect_duplicate_wrapper_defs(&content, &std::collections::HashMap::new()).is_ok());
    }
}

/// A generic shared by several classes is reported with the class that
/// declared it first, and a sidecar accessor with its field and type.
#[test]
fn duplicate_scan_names_first_generic_and_sidecar_producers() {
    let generic = "if (!base::exists(\"Shape_get_area\", mode = \"function\")) {\n  \
                       Shape_get_area <- function(x, ...) UseMethod(\"Shape_get_area\")\n}\n";
    let content = format!(
        "# Generated from Rust source (shape.rs:4:5)\n\
             # Wraps sidecar field `area` on Rust type `Shape` via `C_get` and `C_set`.\n\
             Shape_get_area <- function(x) .Call(C_get, x)\n\
             # Generated from Rust impl `Circle` (circle.rs:9:6)\n{generic}\
             # Generated from Rust impl `Square` (square.rs:9:6)\n{generic}"
    );
    let error = detect_duplicate_wrapper_defs(&content, &std::collections::HashMap::new())
        .expect_err("the generic would replace the sidecar accessor");
    assert!(
        error.contains("function from sidecar field `area` on Rust type `Shape` (shape.rs:4:5)"),
        "{error}"
    );
    assert!(
        error.contains("guarded generic from Rust impl `Circle` (circle.rs:9:6)"),
        "{error}"
    );
    assert!(!error.contains("Square"), "{error}");

    // Reported with the first declaration when the plain binding follows.
    let content = format!(
        "# Generated from Rust impl `Circle` (circle.rs:9:6)\n{generic}\
             # Generated from Rust impl `Square` (square.rs:9:6)\n{generic}\
             # Generated from Rust fn `Shape_get_area` (lib.rs:1:8)\n\
             Shape_get_area <- function(x) .Call(C_area, x)\n"
    );
    let error = detect_duplicate_wrapper_defs(&content, &std::collections::HashMap::new())
        .expect_err("the function would replace the generic");
    assert!(error.contains("`Circle` (circle.rs:9:6)"), "{error}");
    assert!(
        error.contains("Rust fn `Shape_get_area` (lib.rs:1:8)"),
        "{error}"
    );
    assert!(!error.contains("Square"), "{error}");
}

#[test]
fn guarded_generics_recognize_quoted_operator_names() {
    let generic = concat!(
        "if (!base::exists(\"%probe%\", mode = \"function\")) {\n",
        "  `%probe%` <- function(x, ...) UseMethod(\"%probe%\")\n",
        "}\n",
    );
    let content = format!("{generic}`%probe%` <- function(x, y) .Call(C_probe, x, y)\n");
    let error = detect_duplicate_wrapper_defs(&content, &std::collections::HashMap::new())
        .expect_err("quoted assignment names must match the generic name");
    assert!(error.contains("`%probe%`"), "{error}");
}

#[test]
fn duplicate_scan_ignores_local_and_non_generic_guards() {
    let content = concat!(
        "probe <- function(x) {\n",
        "  if (!base::exists(\"probe\", mode = \"function\")) {\n",
        "    probe <- function(x, ...) UseMethod(\"probe\")\n",
        "  }\n",
        "}\n",
        "if (!base::exists(\"cached\", mode = \"function\")) {\n",
        "  cached <- function(x) x\n",
        "}\n",
        "cached <- function(x) .Call(C_cached, x)\n",
    );
    assert!(detect_duplicate_wrapper_defs(content, &std::collections::HashMap::new()).is_ok());
}

#[test]
fn detect_duplicate_cross_impl_block_generic_message() {
    // Two S7 impl blocks both emit `Counter_inc` -- no sidecar involved, so
    // the generic "more than once" message is used.
    let content = concat!(
        "Counter_inc <- function(x, ...) .Call(C_inc_a, x)\n",
        "Counter_inc <- function(x, ...) .Call(C_inc_b, x)\n",
    );
    let map = std::collections::HashMap::new();
    let err = detect_duplicate_wrapper_defs(content, &map).unwrap_err();
    assert!(err.contains("Counter_inc"), "msg: {err}");
    assert!(err.contains("defined more than once"), "msg: {err}");
}

#[test]
fn detect_duplicate_ignores_repeated_s7_method_assignments() {
    // `S7::method(...) <- function` lines are NOT top-level bare defs; a class
    // may legitimately have many method assignments. These must never trip.
    let content = concat!(
        "S7::method(describe, Shape) <- function(x) .Call(C1, x)\n",
        "S7::method(area, Shape) <- function(x) .Call(C2, x)\n",
        "S7::method(describe, Circle) <- function(x) .Call(C3, x)\n",
    );
    let map = std::collections::HashMap::new();
    assert!(detect_duplicate_wrapper_defs(content, &map).is_ok());
}

// endregion

// region: impl blocks merged per type (#1776)

fn widget_path() -> &'static str {
    "pkg::widgets::Widget"
}

fn other_widget_path() -> &'static str {
    "pkg::legacy::Widget"
}

/// An env-class impl block of `Widget` at `lib.rs:<line>`, with the
/// `parts` given as raw-literal text (framed by newlines) and no
/// settings, definitions or member names.
fn widget_block(line: u32, head: &'static str, members: &'static str) -> ClassBlockEntry {
    ClassBlockEntry {
        calls: &[],
        class: ClassNameEntry {
            rust_type: "Widget",
            class_system: "env",
            r_class_name: "Widget",
            field_syntax: false,
            read_only_fields: false,
        },
        type_path: widget_path,
        source_file: "lib.rs",
        source_line: line,
        source_column: 6,
        field_setters: false,
        batch_setter: false,
        unknown_field: false,
        settings: "env",
        parent_name: "",
        parent_type: None,
        constructor: "",
        constructor_inferred: false,
        constructor_candidates: &[],
        coercions: &[],
        coercion_docs: CoercionDocs::Documented,
        demoted: None,
        defines: &[],
        head,
        class_docs: "\n\n",
        class_doc_lines: "\n\n",
        members,
        member_names: &[],
        env: "\n\n",
        tail: "\n\n",
        conversions: "\n\n",
    }
}

fn merged(blocks: &[ClassBlockEntry]) -> Vec<String> {
    merge_class_blocks(blocks, &[])
        .unwrap_or_else(|msg| panic!("{msg}"))
        .into_iter()
        .map(|f| f.content.into_owned())
        .collect()
}

#[test]
fn r6_parameter_fallbacks_use_their_own_class_and_parent_method_docs() {
    let source = r#"#' @param value,by Shared between blocks.
#' @name SharedTopic
Counter <- R6::R6Class("Counter",
    #' .__MX_INHERITED_PARAM__(class="Counter", parent="", method="initialize", param="value")
    initialize = function(value) {}
)
#' @param step Method-specific.
Counter$set("public", "move", function(step) {})
Child <- R6::R6Class("Child", inherit = Counter)
#' .__MX_INHERITED_PARAM__(class="Child", parent="Counter", method="move", param="step")
Child$set("public", "move", function(step) {})
#' .__MX_INHERITED_PARAM__(class="Counter", parent="", method="add", param="by")
Counter$set("public", "add", function(by) {})
#' .__MX_INHERITED_PARAM__(class="Child", parent="Counter", method="other", param="step")
Child$set("public", "other", function(step) {})
    #' .__MX_INHERITED_PARAM__(class="Foreign", parent="other::Parent", method="initialize", param="value")
"#;
    let resolved = resolve_inherited_param_markers(source.to_owned());
    assert!(!resolved.contains(".__MX_INHERITED_PARAM__"), "{resolved}");
    assert_eq!(
        resolved
            .lines()
            .filter(|line| line.contains("(no documentation available)"))
            .collect::<Vec<_>>(),
        [
            "#' @param step (no documentation available)",
            "    #' @param value (no documentation available)"
        ]
    );
}

/// The defining block's topic governs defaults from every block, while
/// an explicit method page (including the original class page) wins.
#[test]
fn class_member_docs_inherit_the_defining_blocks_topic() {
    let mut first = widget_block(10, "\n.__MX_CLASS_DOCS__\nWidget <- new.env()\n", "\n\n");
    first.class_docs = "\n#' @rdname widget_api\n";
    first.defines = &["constructor"];
    let second = widget_block(
        20,
        "\n\n",
        concat!(
            "\n#' @description Author prose.\n",
            "#' @param n Author parameter.\n",
            ".__MX_CLASS_MEMBER_DEFAULT__#' @title Generated title\n",
            ".__MX_CLASS_MEMBER_DEFAULT__#' @param x An object.\n",
            ".__MX_CLASS_MEMBER_DEFAULT__#' @param missing (undocumented)\n",
            ".__MX_CLASS_MEMBER_DEFAULT__#' @rdname Widget\n",
            "#' @name Widget_origin\nWidget_origin <- function(x, n, missing) 1\n\n",
            "#' @rdname Widget\n",
            ".__MX_CLASS_MEMBER_DEFAULT__#' @param n (undocumented)\n",
            "#' @name Widget_explicit\nWidget_explicit <- function(n) 1\n\n",
            "#' @rdname own_page\n#' @order 2\n",
            "Widget_own <- function() 1\n\n",
            "#' @describeIn widget_api A described member.\n",
            "Widget_described <- function() 1\n",
        ),
    );
    let output = merged(&[second, first]).remove(0);
    assert!(
        output.contains(concat!(
            "#' @description Author prose.\n#' @param n Author parameter.\n",
            "#' @rdname widget_api\n#' @name Widget_origin\n#' @order NaN\n",
            "Widget_origin <- function(x, n, missing) 1"
        )),
        "{output}"
    );
    assert!(
        output.contains("#' @rdname Widget\n#' @param n (undocumented)"),
        "{output}"
    );
    assert!(
        output.contains("#' @rdname own_page\n#' @order 2\nWidget_own"),
        "{output}"
    );
    assert!(
        output.contains("#' @describeIn widget_api A described member.\nWidget_described"),
        "{output}"
    );
    assert!(!output.contains(CLASS_MEMBER_DEFAULT_PREFIX), "{output}");
    assert!(!output.contains("Generated title"), "{output}");
    assert!(!output.contains("@param missing"), "{output}");
}

#[test]
fn class_params_replace_member_defaults_only_on_the_shared_page() {
    let mut first = widget_block(10, "\n.__MX_CLASS_DOCS__\nNULL\n", "\n\n");
    first.class_docs = "\n#' @param x,y Coordinates.\n";
    let second = widget_block(
        20,
        "\n\n",
        concat!(
            "\n.__MX_CLASS_MEMBER_DEFAULT__#' @rdname Widget\n",
            ".__MX_CLASS_MEMBER_DEFAULT__#' @param x An object.\n",
            ".__MX_CLASS_MEMBER_DEFAULT__#' @param y (undocumented)\n",
            "#' @param z Authored.\nWidget_call <- function(x, y, z) x\n",
            "#' @rdname Widget\n#' @param x Authored.\nWidget_other <- function(x) x\n",
        ),
    );
    let output = merged(&[first, second]).remove(0);
    assert!(output.contains("@param x,y Coordinates."), "{output}");
    assert!(output.contains("@param z Authored."), "{output}");
    assert!(output.contains("@param x Authored."), "{output}");
    assert!(!output.contains("An object."), "{output}");
    assert!(!output.contains("(undocumented)"), "{output}");
}

#[test]
fn class_member_docs_keep_default_page_and_author_order() {
    let member = concat!(
        ".__MX_CLASS_MEMBER_DEFAULT__#' @rdname Widget\n",
        ".__MX_CLASS_MEMBER_DEFAULT__#' @param x An object.\n",
        "#' @order 3\nWidget_value <- function(x) x\n",
    );
    assert_eq!(
        resolve_class_member_docs(member, "Widget", "Widget", &[]),
        concat!(
            "#' @rdname Widget\n#' @param x An object.\n",
            "#' @order 3\nWidget_value <- function(x) x\n",
        )
    );
    assert_eq!(
        resolve_class_member_docs(member, "Widget", "widget_api", &[]),
        "#' @rdname widget_api\n#' @order 3\nWidget_value <- function(x) x\n"
    );
}

/// The docs-only block of a class the package names and builds itself
/// is written when an impl block's docs say something, and dropped up
/// to its `NULL` when they name a page at most (#1918).
#[test]
fn docs_only_class_block_needs_something_to_say() {
    const HEAD: &str = "\n.__MX_CLASS_DOCS_ONLY__\n\
                            .__MX_CLASS_DEFAULT__#' @title widget_rec S3 Class\n\
                            .__MX_CLASS_DEFAULT__#' @name widget_rec\n\
                            .__MX_CLASS_DOCS__\n.__MX_CLASS_DOC_LINES__\nNULL\n\n";
    let with_docs = |first_docs: &'static str, second_docs: &'static str| {
        let mut first = widget_block(10, HEAD, "\n# first\n");
        first.class_docs = first_docs;
        let mut second = widget_block(20, "\n\n", "\n# second\n");
        second.class_docs = second_docs;
        merged(&[first, second]).remove(0)
    };

    let silent = with_docs("\n\n", "\n\n");
    assert!(!silent.contains("widget_rec"), "{silent}");
    assert!(!silent.contains("NULL"), "{silent}");
    assert!(
        silent.contains("# first") && silent.contains("# second"),
        "{silent}"
    );

    let page_only = with_docs("\n#' @rdname widget_rec\n", "\n\n");
    assert!(!page_only.contains("NULL"), "{page_only}");

    let documented = with_docs("\n\n", "\n#' @description Records the package builds.\n");
    assert!(
        documented.contains(
            "#' @title widget_rec S3 Class\n#' @name widget_rec\n\
                 #' @description Records the package builds.\nNULL\n"
        ),
        "{documented}"
    );

    let titled = with_docs(
        "\n\n",
        "\n#' @title Package records\n#' @description Records.\n",
    );
    assert!(!titled.contains("S3 Class"), "{titled}");
    assert!(titled.contains("#' @title Package records\n"), "{titled}");
}

#[test]
fn merge_defines_the_class_once_with_every_blocks_members() {
    let mut ctor = widget_block(
        10,
        "\n#' Widget\n.__MX_CLASS_DOC_LINES__\n#' @export\nWidget <- new.env()\n",
        "\nWidget$get <- function() 1\n",
    );
    ctor.defines = &["a constructor"];
    ctor.class_doc_lines = "\n#' @importFrom lifecycle deprecate_warn\n";
    ctor.tail = "\n`$.Widget` <- function(self, name) NULL\n";
    let mut more = widget_block(
        40,
        "\n#' Widget\n.__MX_CLASS_DOC_LINES__\n#' @export\nWidget <- new.env()\n",
        "\nWidget$set <- function() 2\n",
    );
    more.class_doc_lines =
        "\n#' @importFrom lifecycle deprecate_warn\n#' @importFrom lifecycle badge\n";
    // The registration order of the blocks doesn't matter.
    let classes = merged(&[more, ctor]);
    assert_eq!(classes.len(), 1);
    assert_eq!(
        classes[0],
        "# Generated from Rust impl `Widget` (lib.rs:10:6)\n\
             #' Widget\n\
             #' @importFrom lifecycle deprecate_warn\n\
             #' @importFrom lifecycle badge\n\
             #' @export\n\
             Widget <- new.env()\n\
             Widget$get <- function() 1\n\
             \n\
             # Generated from Rust impl `Widget` (lib.rs:40:6)\n\
             Widget$set <- function() 2\n\
             \n\
             # Generated from Rust impl `Widget` (lib.rs:10:6)\n\
             `$.Widget` <- function(self, name) NULL"
    );
}

#[test]
fn merge_defines_the_class_from_the_block_with_the_constructor() {
    let first = widget_block(10, "\nWidget <- new.env() # first\n", "\nWidget$a <- 1\n");
    let mut ctor = widget_block(40, "\nWidget <- new.env() # ctor\n", "\nWidget$b <- 2\n");
    ctor.defines = &["a constructor"];
    let classes = merged(&[first, ctor]);
    assert_eq!(
        classes[0],
        "# Generated from Rust impl `Widget` (lib.rs:40:6)\n\
             Widget <- new.env() # ctor\n\
             \n\
             # Generated from Rust impl `Widget` (lib.rs:10:6)\n\
             Widget$a <- 1\n\
             \n\
             # Generated from Rust impl `Widget` (lib.rs:40:6)\n\
             Widget$b <- 2"
    );
    // Without one, the first block in source order defines the class.
    let first = widget_block(10, "\nWidget <- new.env() # first\n", "\n\n");
    let second = widget_block(40, "\nWidget <- new.env() # second\n", "\n\n");
    assert_eq!(
        merged(&[second, first])[0],
        "# Generated from Rust impl `Widget` (lib.rs:10:6)\nWidget <- new.env() # first"
    );
}

#[test]
fn merge_keeps_one_block_as_written() {
    // The head's blank last line separates it from the members.
    let mut block = widget_block(
        10,
        "\n#' Widget\n.__MX_CLASS_DOC_LINES__\n#' @export\nWidget <- new.env()\n\n",
        "\nWidget$get <- function() 1\n",
    );
    block.tail = "\nWidget$lock()\n";
    assert_eq!(
        merged(&[block])[0],
        "# Generated from Rust impl `Widget` (lib.rs:10:6)\n\
             #' Widget\n\
             #' @export\n\
             Widget <- new.env()\n\
             \n\
             Widget$get <- function() 1\n\
             Widget$lock()"
    );
}

#[test]
fn merge_refuses_blocks_with_different_settings() {
    // `@noRd` on one block only: the other's methods would be documented
    // on a page that does not exist.
    let mut hidden = widget_block(10, "\n\n", "\n\n");
    hidden.settings = "env, @noRd";
    let plain = widget_block(40, "\n\n", "\n\n");
    let msg = merge_class_blocks(&[hidden, plain], &[])
        .err()
        .expect("settings differ");
    assert!(
        msg.contains("the impl blocks of `Widget` disagree on the class settings"),
        "{msg}"
    );
    assert!(
        msg.contains("`env, @noRd` on `impl Widget` (lib.rs:10)"),
        "{msg}"
    );
    assert!(msg.contains("`env` on `impl Widget` (lib.rs:40)"), "{msg}");
}

/// A class block of the type `path` returns, and of another type than
/// `widget_block`'s. `head` names a parent the block doesn't, if any.
fn class_block(
    rust_type: &'static str,
    path: fn() -> &'static str,
    system: &'static str,
    line: u32,
    head: &'static str,
) -> ClassBlockEntry {
    let mut block = widget_block(line, head, "\n\n");
    block.class.rust_type = rust_type;
    block.class.r_class_name = rust_type;
    block.type_path = path;
    block.class.class_system = system;
    block.settings = system;
    block
}

const GADGET: &str = "\nGadget <- S7::new_class(\"Gadget\", parent = \
     .__MX_CLASS_REF_11.__mx_parent__, constructor = .__MX_CLASS_REF_CTOR.11.__mx_parent__)\n";

/// `Gadget`, whose `RSubclass::Parent` is `pkg::widgets::Widget`.
fn gadget_block(line: u32) -> ClassBlockEntry {
    let mut block = class_block("Gadget", || "pkg::Gadget", "s7", line, GADGET);
    block.parent_type = Some(widget_path);
    block
}

#[test]
fn merge_writes_the_typed_parent_as_the_attribute_names_it() {
    let widget = || class_block("Widget", widget_path, "s7", 10, "\n\n");
    let texts = merged(&[widget(), gadget_block(40)]);
    assert_eq!(
        texts[1],
        "# Generated from Rust impl `Gadget` (lib.rs:40:6)\n\
         Gadget <- S7::new_class(\"Gadget\", parent = .__MX_CLASS_REF_6.Widget__, \
         constructor = .__MX_CLASS_REF_CTOR.6.Widget__)"
    );
    let classes = [ClassNameEntry {
        rust_type: "Widget",
        r_class_name: "Tool",
        class_system: "s7",
        field_syntax: false,
        read_only_fields: false,
    }];
    assert_eq!(
        resolve_refs(&texts[1], &classes),
        "# Generated from Rust impl `Gadget` (lib.rs:40:6)\n\
         Gadget <- S7::new_class(\"Gadget\", parent = Tool, \
         constructor = .miniextendr_namespace$Tool)"
    );

    // An attribute next to it can name the parent by its Rust or its R name,
    // on every block of the type or on some.
    for name in ["Widget", "Tool"] {
        let mut parent = widget();
        parent.class.r_class_name = "Tool";
        let mut named = gadget_block(60);
        named.parent_name = name;
        named.head = "\n\n";
        assert_eq!(merged(&[parent, gadget_block(40), named]).len(), 2);
    }
}

#[test]
fn merge_refuses_a_parent_it_cannot_give_the_class() {
    let refusal = |blocks: &[ClassBlockEntry]| {
        merge_class_blocks(blocks, &[])
            .err()
            .expect("the parent is refused")
    };

    // The attribute names another class than the trait, on either block.
    let widget = || class_block("Widget", widget_path, "s7", 10, "\n\n");
    for name in ["Other", "pkg::Widget"] {
        let mut named = gadget_block(60);
        named.parent_name = name;
        assert_eq!(
            refusal(&[widget(), gadget_block(40), named]),
            format!(
                "miniextendr: `Gadget` has two parents: `s7(parent = {name:?})` on \
                 `impl Gadget` (lib.rs:60), and `pkg::widgets::Widget` in `impl \
                 RSubclass for pkg::Gadget`. Keep one of them."
            )
        );
    }

    // The parent has no class, or one of another system.
    let msg = refusal(&[gadget_block(40)]);
    assert!(
        msg.contains(
            "`impl RSubclass for pkg::Gadget` makes `pkg::widgets::Widget` the parent of the \
             class on `impl Gadget` (lib.rs:40), but `pkg::widgets::Widget` has no `#[miniextendr(s7)]` impl \
             block"
        ),
        "{msg}"
    );
    let msg = refusal(&[
        class_block("Widget", widget_path, "r6", 10, "\n\n"),
        gadget_block(40),
    ]);
    assert!(
        msg.contains(
            "the two use different class systems: `s7` there, `r6` on `impl Widget` (lib.rs:10)"
        ),
        "{msg}"
    );

    // Without the trait, each block states the parent.
    let mut named = class_block("Gadget", || "pkg::Gadget", "r6", 40, "\n\n");
    named.parent_name = "Widget";
    let silent = class_block("Gadget", || "pkg::Gadget", "r6", 60, "\n\n");
    let msg = refusal(&[named, silent]);
    assert!(
        msg.contains(
            "the impl blocks of `Gadget` disagree on the parent class: `r6(inherit = \
             \"Widget\")` on `impl Gadget` (lib.rs:40), none on `impl Gadget` (lib.rs:60)"
        ),
        "{msg}"
    );
}

#[test]
fn merge_refuses_two_defining_blocks() {
    let mut ctor = widget_block(10, "\n\n", "\n\n");
    ctor.defines = &["a constructor"];
    let mut props = widget_block(40, "\n\n", "\n\n");
    props.defines = &["a constructor", "S7 properties"];
    let msg = merge_class_blocks(&[ctor, props], &[])
        .err()
        .expect("two blocks define the class");
    assert!(
        msg.contains(
            "two impl blocks of `Widget` each define the class: `impl Widget` (lib.rs:10) \
                 has a constructor, `impl Widget` (lib.rs:40) has a constructor and S7 \
                 properties."
        ),
        "{msg}"
    );
    assert!(
        msg.contains("move what `impl Widget` (lib.rs:40) has into `impl Widget` (lib.rs:10)"),
        "{msg}"
    );
}

#[test]
fn merge_refuses_a_member_bound_by_two_blocks() {
    let mut first = widget_block(10, "\n\n", "\n\n");
    first.member_names = &["`Widget$get`", "`Widget$set`"];
    let mut second = widget_block(40, "\n\n", "\n\n");
    second.member_names = &["`Widget$get`"];
    let msg = merge_class_blocks(&[first, second], &[])
        .err()
        .expect("`$get` is bound twice");
    assert!(
        msg.contains(
            "two impl blocks of `Widget` define `Widget$get`: `impl Widget` (lib.rs:10) \
                 and `impl Widget` (lib.rs:40)."
        ),
        "{msg}"
    );
    assert!(!msg.contains("Widget$set"), "{msg}");
}

#[test]
fn merge_refuses_two_types_with_one_class_name() {
    // Same identifier, different modules: two types, not two blocks of one.
    let mine = widget_block(10, "\nWidget <- new.env()\n", "\n\n");
    let mut theirs = widget_block(40, "\nWidget <- new.env()\n", "\n\n");
    theirs.type_path = other_widget_path;
    theirs.source_file = "legacy.rs";
    let msg = merge_class_blocks(&[mine, theirs], &[])
        .err()
        .expect("one class, two types");
    assert!(
        msg.contains(
            "R class `Widget` is claimed by two Rust types, `pkg::legacy::Widget` \
                 (`impl Widget` (legacy.rs:40)) and `pkg::widgets::Widget` \
                 (`impl Widget` (lib.rs:10))"
        ),
        "{msg}"
    );
}

/// A class head as the class generators write it: generated defaults, the
/// docs and doc-lines markers, then the class object.
const DOCUMENTED_HEAD: &str = "\n\
        .__MX_CLASS_DEFAULT__#' @title Widget Class\n\
        .__MX_CLASS_DEFAULT__#' @name Widget\n\
        .__MX_CLASS_DEFAULT__#' @rdname Widget\n\
        .__MX_CLASS_DOCS__\n\
        .__MX_CLASS_DEFAULT__#' @param .ptr Internal pointer.\n\
        #' @source Generated by miniextendr\n\
        .__MX_CLASS_DOC_LINES__\n\
        .__MX_CLASS_DEFAULT__#' @export\n\
        Widget <- new.env()\n";

#[test]
fn merge_writes_every_blocks_docs_after_the_definers() {
    let mut ctor = widget_block(40, DOCUMENTED_HEAD, "\n\n");
    ctor.defines = &["a constructor"];
    ctor.class_docs = "\n#' @description Widgets hold a value.\n#' @importFrom stats median\n";
    let mut first = widget_block(10, DOCUMENTED_HEAD, "\n\n");
    first.class_docs = "\n#' @description More methods.\n#' @details One.\n#'\n#' }\n\
                            #' @importFrom stats median\n#' @export\n";
    let mut last = widget_block(70, DOCUMENTED_HEAD, "\n\n");
    last.class_docs = "\n#' @details Two.\n#'\n#' }\n#' @param .ptr Pointer.\n";
    let classes = merged(&[last, first, ctor]);
    // The defining block's docs, then the others' in source order; an
    // identical tag once, the blank and `}` lines of two tags each kept;
    // a default another block writes itself gives way.
    assert_eq!(
        classes[0],
        "# Generated from Rust impl `Widget` (lib.rs:40:6)\n\
             #' @title Widget Class\n\
             #' @name Widget\n\
             #' @rdname Widget\n\
             #' @description Widgets hold a value.\n\
             #' @importFrom stats median\n\
             #' @description More methods.\n\
             #' @details One.\n\
             #'\n\
             #' }\n\
             #' @export\n\
             #' @details Two.\n\
             #'\n\
             #' }\n\
             #' @param .ptr Pointer.\n\
             #' @source Generated by miniextendr\n\
             Widget <- new.env()"
    );
}

#[test]
fn merge_takes_the_title_from_any_block() {
    let mut ctor = widget_block(10, DOCUMENTED_HEAD, "\n\n");
    ctor.defines = &["a constructor"];
    let mut more = widget_block(40, DOCUMENTED_HEAD, "\n\n");
    more.class_docs = "\n#' @title Widgets\n#' @rdname Widget\n";
    let classes = merged(&[ctor, more]);
    assert!(
        classes[0].starts_with(
            "# Generated from Rust impl `Widget` (lib.rs:10:6)\n\
                 #' @name Widget\n\
                 #' @title Widgets\n\
                 #' @rdname Widget\n\
                 #' @param .ptr Internal pointer.\n"
        ),
        "{}",
        classes[0]
    );
}

#[test]
fn merge_drops_a_member_default_another_block_documents() {
    let mut ctor = widget_block(10, DOCUMENTED_HEAD, "\n\n");
    ctor.defines = &["a constructor"];
    ctor.class_docs = "\n#' @field doubled Twice the value.\n#' @inheritParams widget_ops\n";
    let mut more = widget_block(40, DOCUMENTED_HEAD, "\n\n");
    more.class_doc_lines = "\n.__MX_CLASS_DEFAULT__#' @field doubled Active binding.\n\
                                .__MX_CLASS_DEFAULT__#' @field halved Active binding.\n";
    let class = &merged(&[ctor, more])[0];
    assert!(
        class.contains("#' @field doubled Twice the value.\n"),
        "{class}"
    );
    assert!(!class.contains("@field doubled Active binding."), "{class}");
    assert!(
        class.contains("#' @field halved Active binding.\n"),
        "{class}"
    );
    // The defining block's own docs were seen when its defaults were
    // generated: its `@param .ptr` default stays.
    assert!(
        class.contains("#' @param .ptr Internal pointer.\n"),
        "{class}"
    );
}

#[test]
fn merge_refuses_two_titles() {
    let mut ctor = widget_block(10, DOCUMENTED_HEAD, "\n\n");
    ctor.defines = &["a constructor"];
    ctor.class_docs = "\n#' @title Widgets\n";
    let mut more = widget_block(40, DOCUMENTED_HEAD, "\n\n");
    more.class_docs = "\n#' @title Gadgets\n";
    let same = widget_block(70, DOCUMENTED_HEAD, "\n\n");
    let msg = merge_class_blocks(&[ctor, more, same], &[])
        .err()
        .expect("two titles");
    assert_eq!(
        msg,
        "miniextendr: the impl blocks of `Widget` give the class two titles: \
             `impl Widget` (lib.rs:10) has `@title Widgets`, `impl Widget` (lib.rs:40) has \
             `@title Gadgets`. A type's impl blocks merge into one class with one help \
             page: keep one `@title` (#1776)."
    );
}

#[test]
fn merge_refuses_a_page_other_than_the_definers() {
    let mut ctor = widget_block(10, DOCUMENTED_HEAD, "\n\n");
    ctor.defines = &["a constructor"];
    let mut more = widget_block(40, DOCUMENTED_HEAD, "\n\n");
    more.class_docs = "\n#' @rdname widget_ops\n";
    let msg = merge_class_blocks(&[ctor, more], &[])
        .err()
        .expect("two pages");
    assert_eq!(
        msg,
        "miniextendr: the impl blocks of `Widget` put the class on two help pages: \
             `impl Widget` (lib.rs:10), which defines the class, has `@rdname Widget`, and \
             `impl Widget` (lib.rs:40) has `@rdname widget_ops`. The block that defines \
             the class decides its page: move `@rdname widget_ops` into `impl Widget` \
             (lib.rs:10), or remove it (#1776)."
    );
}

#[test]
fn merge_reports_every_problem_at_once() {
    let mut first = widget_block(10, "\n\n", "\n\n");
    first.defines = &["a constructor"];
    first.member_names = &["`Widget$get`"];
    let mut second = widget_block(40, "\n\n", "\n\n");
    second.defines = &["a constructor"];
    second.member_names = &["`Widget$get`"];
    second.settings = "env, internal";
    let msg = merge_class_blocks(&[first, second], &[])
        .err()
        .expect("three problems");
    assert_eq!(msg.lines().count(), 3, "{msg}");
}

// endregion

// region: the constructor decided per type

/// A block of `Widget` that infers `from_value` as its constructor: its
/// own rendering defines the class with it, its `demoted` one keeps it a
/// static method.
fn inferring_block(line: u32) -> ClassBlockEntry {
    let mut demoted = widget_block(
        line,
        "\nWidget <- new.env() # no constructor\n",
        "\nWidget$from_value <- function(x) 1\n",
    );
    demoted.constructor_candidates = &["from_value"];
    let mut block = widget_block(
        line,
        "\nWidget <- new.env() # from_value\nWidget$new <- function(x) 1\n",
        "\n\n",
    );
    block.constructor = "from_value";
    block.constructor_inferred = true;
    block.constructor_candidates = &["from_value"];
    block.defines = &["the inferred constructor `from_value`"];
    block.demoted = Some(Box::leak(Box::new(demoted)));
    block
}

#[test]
fn a_lone_candidate_is_the_constructor_whichever_block_has_it() {
    let methods = widget_block(10, "\nWidget <- new.env() # first\n", "\nWidget$get <- 2\n");
    let classes = merged(&[methods, inferring_block(40)]);
    assert_eq!(
        classes[0],
        "# Generated from Rust impl `Widget` (lib.rs:40:6)\n\
             Widget <- new.env() # from_value\n\
             Widget$new <- function(x) 1\n\
             \n\
             # Generated from Rust impl `Widget` (lib.rs:10:6)\n\
             Widget$get <- 2"
    );
}

#[test]
fn a_declared_constructor_keeps_the_candidate_a_static_method() {
    let mut new = widget_block(10, "\nWidget <- new.env() # new\n", "\n\n");
    new.constructor = "new";
    new.constructor_candidates = &["from_file"];
    new.defines = &["a constructor"];
    let classes = merged(&[inferring_block(40), new]);
    assert_eq!(
        classes[0],
        "# Generated from Rust impl `Widget` (lib.rs:10:6)\n\
             Widget <- new.env() # new\n\
             \n\
             # Generated from Rust impl `Widget` (lib.rs:40:6)\n\
             Widget$from_value <- function(x) 1"
    );
}

#[test]
fn candidates_in_two_blocks_without_a_declared_constructor_are_refused() {
    let mut other = widget_block(10, "\n\n", "\n\n");
    other.constructor_candidates = &["empty", "from_file"];
    let msg = merge_class_blocks(&[other, inferring_block(40)], &[])
        .err()
        .expect("three candidates");
    assert!(
        msg.contains(
            "`Widget` has several methods that could be its constructor, and none is \
                 declared: `empty`, `from_file` in `impl Widget` (lib.rs:10); `from_value` in \
                 `impl Widget` (lib.rs:40)."
        ),
        "{msg}"
    );
    assert!(msg.contains("`#[miniextendr(constructor)]`"), "{msg}");
    // The candidates are the only problem reported.
    assert_eq!(msg.lines().count(), 1, "{msg}");
}

// endregion

// region: the class environment decided per type (#2264, #2289)

/// The class environment of `Widget` as the macro writes it, with its
/// roxygen block, framed like a part.
const WIDGET_ENV: &str =
    "\n#' @rdname Widget\n#' @export\nWidget <- new.env(parent = emptyenv())\n\n";

/// An S3 impl block of `Widget` without a constructor, as the macro emits
/// it: its page on `NULL`, a method, and the class environment as its `env`
/// part.
fn s3_widget_block() -> ClassBlockEntry {
    let mut block = widget_block(
        10,
        "\n#' @title Widget S3 Class\n#' @name Widget\nNULL\n\n",
        "\nsize.Widget <- function(x, ...) 1\n\n",
    );
    block.settings = "s3";
    block.env = WIDGET_ENV;
    block
}

/// An S3 impl block of `Widget` with the constructor `new`, as the macro
/// emits it: the class environment and its `$new` binding are the tail, and
/// the env part is empty.
fn s3_constructor_block(line: u32) -> ClassBlockEntry {
    let mut block = widget_block(
        line,
        "\n#' @title Widget S3 Class\n#' @name Widget\nnew_widget <- function() 1\n\n",
        "\n\n",
    );
    block.settings = "s3";
    block.constructor = "new";
    block.defines = &["a constructor"];
    block.tail = "\n#' @rdname Widget\n#' @export\nWidget <- new.env(parent = emptyenv())\n\n\
                  Widget$new <- new_widget\n\n";
    block
}

/// A vctrs impl block of `Widget`, as the macro emits it: the class page on
/// the constructor `new_widget()` when `constructor` is set, the
/// self-coercion methods, and the class environment as its `env` part.
fn vctrs_widget_block(constructor: bool) -> ClassBlockEntry {
    let mut block = widget_block(
        10,
        if constructor {
            "\n#' @title Widget vctrs S3 Class\n#' @name Widget\n\
             new_widget <- function(x) vctrs::new_vctr(x, class = \"Widget\")\n\n\
             vec_cast.Widget.Widget <- function(x, to, ...) x\n\n"
        } else {
            "\n#' @title Widget vctrs S3 Class\n#' @name Widget\nNULL\n\n\
             vec_cast.Widget.Widget <- function(x, to, ...) x\n\n"
        },
        "\nwidget_total <- function(x) 1\n\n",
    );
    block.settings = "vctrs(kind = \"vctr\")";
    if constructor {
        block.constructor = "new";
        block.defines = &["a constructor"];
    }
    block.env = WIDGET_ENV;
    block
}

/// A trait namespace registered for `Widget`.
const WIDGET_NAMESPACE: TraitImplEntry = TraitImplEntry {
    calls: &[],
    type_path: widget_path,
    trait_name: "Probe",
    class_system: "s3",
    binds_namespace: true,
    r6_generator_binding: false,
    default_topic: "Widget",
    wrapper: &RWrapperEntry {
        priority: RWrapperPriority::TraitImpl,
        source_file: "traits.rs",
        source_line: 20,
        content: "",
    },
    coercion: None,
};

#[test]
fn trait_namespace_leaves_r6_instance_members_alone() {
    let mut block = widget_block(10, "", "");
    block.class.class_system = "r6";
    block.member_names = &["the R6 member `Probe`"];
    let entry = TraitImplEntry {
        class_system: "r6",
        ..WIDGET_NAMESPACE
    };
    assert!(merge_class_blocks(&[block], &[entry]).is_ok());
}

#[test]
fn trait_namespace_checks_only_bindings_on_the_same_class() {
    let mut block = widget_block(10, "", "");
    block.member_names = &["`Widget$Probe`"];
    let impls = [
        TraitImplEntry {
            binds_namespace: false,
            ..WIDGET_NAMESPACE
        },
        TraitImplEntry {
            type_path: other_widget_path,
            ..WIDGET_NAMESPACE
        },
        TraitImplEntry {
            trait_name: "Other",
            ..WIDGET_NAMESPACE
        },
    ];
    assert!(merge_class_blocks(&[block], &impls).is_ok());
}

#[test]
fn trait_system_uses_the_concrete_type_and_accepts_s3() {
    let mut block = widget_block(10, "", "");
    block.class.class_system = "r6";
    let impls = [
        WIDGET_NAMESPACE,
        TraitImplEntry {
            binds_namespace: false,
            class_system: "r6",
            ..WIDGET_NAMESPACE
        },
        TraitImplEntry {
            type_path: other_widget_path,
            class_system: "s4",
            ..WIDGET_NAMESPACE
        },
    ];
    assert!(merge_class_blocks(&[block], &impls).is_ok());
}

#[test]
fn trait_without_local_class_keeps_its_generated_topic() {
    let entry = TraitImplEntry {
        wrapper: &RWrapperEntry {
            priority: RWrapperPriority::TraitImpl,
            source_file: "traits.rs",
            source_line: 20,
            content: ".__MX_CLASS_MEMBER_DEFAULT__#' @rdname Widget\nWidget$Probe$value <- function() 1",
        },
        ..WIDGET_NAMESPACE
    };
    let fragments = merge_class_blocks(&[], &[entry]).unwrap();
    assert_eq!(fragments.len(), 1);
    assert_eq!(
        fragments[0].content,
        "#' @rdname Widget\nWidget$Probe$value <- function() 1"
    );
}

// region: the trait form of `as = "..."` (#3016)

/// `#[miniextendr] impl RCoerceNumeric for Widget`, as the macro registers it.
const WIDGET_AS_DOUBLE: TraitImplEntry = TraitImplEntry {
    trait_name: "RCoerceNumeric",
    binds_namespace: false,
    wrapper: &RWrapperEntry {
        priority: RWrapperPriority::TraitImpl,
        source_file: "text.rs",
        source_line: 4,
        content: "# header\n\
                  #' @description Doubles.\n\
                  #' @name as.double..__MX_COERCION_CLASS__\n\
                  .__MX_CLASS_MEMBER_DEFAULT__#' @rdname .__MX_COERCION_CLASS__\n\
                  .__MX_CLASS_MEMBER_DEFAULT__#' @param x An object.\n\
                  #' @method as.double .__MX_COERCION_CLASS__\n\
                  #' @export\n\
                  as.double..__MX_COERCION_CLASS__ <- function(x, ...) 1",
    },
    coercion: Some(CoercionImplEntry {
        generic: "as.double",
        undocumented: "undocumented.__MX_COERCION_CLASS__",
        local: "local.__MX_COERCION_CLASS__",
    }),
    ..WIDGET_NAMESPACE
};

/// `Widget`'s only class block is `block`: the text of its trait impl.
fn coercion_text(block: ClassBlockEntry, entry: TraitImplEntry) -> String {
    merge_class_blocks(&[block], &[entry])
        .unwrap_or_else(|msg| panic!("{msg}"))
        .remove(1)
        .content
        .into_owned()
}

/// The class's R name and help page reach a trait impl written elsewhere.
#[test]
fn coercion_impl_takes_the_name_and_page_of_the_class() {
    let mut block = widget_block(10, "", "");
    block.class.r_class_name = "gadget";
    assert_eq!(
        coercion_text(block, WIDGET_AS_DOUBLE),
        "# header\n\
         #' @description Doubles.\n\
         #' @name as.double.gadget\n\
         #' @rdname gadget\n\
         #' @param x An object.\n\
         #' @method as.double gadget\n\
         #' @export\n\
         as.double.gadget <- function(x, ...) 1"
    );

    let mut block = widget_block(10, "", "");
    block.class_docs = "\n#' @rdname tools\n";
    let text = coercion_text(block, WIDGET_AS_DOUBLE);
    assert!(text.contains("#' @rdname tools\n"), "{text}");
    assert!(!text.contains("@param x"), "{text}");
    assert!(text.contains("#' @order NaN"), "{text}");
}

/// The class decides whether its conversions are documented and registered.
#[test]
fn coercion_impl_follows_the_class_settings() {
    for (docs, expected) in [
        (CoercionDocs::Undocumented, "undocumentedWidget"),
        (CoercionDocs::Local, "localWidget"),
    ] {
        let mut block = widget_block(10, "", "");
        block.coercion_docs = docs;
        assert_eq!(coercion_text(block, WIDGET_AS_DOUBLE), expected);
    }
}

/// Only the writer knows whether the page that the method names is the
/// class's: there it documents its arguments, on another page the topic does.
#[test]
fn coercion_impl_on_a_page_of_its_own() {
    const NAMED: TraitImplEntry = TraitImplEntry {
        wrapper: &RWrapperEntry {
            priority: RWrapperPriority::TraitImpl,
            source_file: "text.rs",
            source_line: 4,
            content: "#' @rdname gadget\n\
                      .__MX_CLASS_MEMBER_DEFAULT__#' @param x An object.\n\
                      .__MX_CLASS_MEMBER_DEFAULT__#' @order NaN\n\
                      as.double..__MX_COERCION_CLASS__ <- function(x, ...) 1",
        },
        ..WIDGET_AS_DOUBLE
    };
    let mut block = widget_block(10, "", "");
    block.class.r_class_name = "gadget";
    assert_eq!(
        coercion_text(block, NAMED),
        "#' @rdname gadget\n#' @param x An object.\nas.double.gadget <- function(x, ...) 1"
    );
    assert_eq!(
        coercion_text(widget_block(10, "", ""), NAMED),
        "#' @rdname gadget\n#' @order NaN\nas.double.Widget <- function(x, ...) 1"
    );
}

/// A class has one method per generic. Every other one is named with its
/// place: a method of either form, on any block, for either name of
/// `as.double()`.
#[test]
fn coercion_methods_for_one_generic_are_refused() {
    let mut first = widget_block(10, "", "");
    first.coercions = &[("as.double", "size"), ("as.list", "parts")];
    let mut second = widget_block(30, "", "");
    second.coercions = &[("as.double", "weight")];
    let msg = merge_class_blocks(&[first, second], &[WIDGET_AS_DOUBLE])
        .err()
        .unwrap();
    assert_eq!(
        msg,
        "miniextendr: the R class of `pkg::widgets::Widget` has 3 `as.double()` methods: \
         `size` in `impl Widget` (lib.rs:10), `weight` in `impl Widget` (lib.rs:30), \
         `impl RCoerceNumeric for Widget` (text.rs:4). R keeps one method per generic and class, \
         so remove the others. `as = \"numeric\"`, `as = \"double\"` and `RCoerceNumeric` all \
         write this method."
    );
}

/// An S3 method needs a class. A type whose class block is behind a `cfg` has
/// none in some builds, and a vctrs class has no Rust value for `&self`.
#[test]
fn coercion_impl_needs_a_class_with_rust_values() {
    let msg = merge_class_blocks(&[], &[WIDGET_AS_DOUBLE]).err().unwrap();
    assert!(
        msg.contains("`impl RCoerceNumeric for Widget` (text.rs:4) writes an `as.double()` method")
            && msg.contains("`#[miniextendr(s3)] impl Widget {}`")
            && msg.contains("the same `#[cfg]`"),
        "{msg}"
    );
    let mut vctrs = vctrs_widget_block(false);
    vctrs.class.class_system = "vctrs";
    let msg = merge_class_blocks(&[vctrs], &[WIDGET_AS_DOUBLE])
        .err()
        .unwrap();
    assert!(
        msg.contains("makes `Widget` a vctrs class") && msg.contains("vctrs::vec_cast()"),
        "{msg}"
    );
}
// endregion

/// The classes `blocks` merge into, with `trait_namespaces` registered.
fn merged_with(blocks: &[ClassBlockEntry], trait_namespaces: &[TraitImplEntry]) -> String {
    merge_class_blocks(blocks, trait_namespaces)
        .unwrap_or_else(|msg| panic!("{msg}"))
        .remove(0)
        .content
        .into_owned()
}

/// Without a trait impl writing into it, nothing lands in the class
/// environment: it is not written, nor exported, and no header is left
/// behind for the parts after the members.
#[test]
fn class_env_without_a_trait_namespace_is_dropped() {
    assert_eq!(
        merged_with(&[s3_widget_block()], &[]),
        "# Generated from Rust impl `Widget` (lib.rs:10:6)\n\
         #' @title Widget S3 Class\n\
         #' @name Widget\n\
         NULL\n\
         \n\
         size.Widget <- function(x, ...) 1\n"
    );
}

/// A trait impl's `Class$Trait` namespace keeps the environment.
#[test]
fn class_env_with_a_trait_namespace_is_kept() {
    let output = merged_with(&[s3_widget_block()], &[WIDGET_NAMESPACE]);
    assert!(
        output.contains(
            "size.Widget <- function(x, ...) 1\n\n\
             #' @rdname Widget\n\
             #' @export\n\
             Widget <- new.env(parent = emptyenv())"
        ),
        "{output}"
    );
}

/// An S3 constructor's environment is its tail, written before `Class$new`
/// whether or not a trait impl writes into it, and only once when one does.
#[test]
fn s3_constructor_env_is_the_tail() {
    for namespaces in [&[][..], &[WIDGET_NAMESPACE][..]] {
        let output = merged_with(&[s3_constructor_block(10)], namespaces);
        assert!(
            output.contains(
                "Widget <- new.env(parent = emptyenv())\n\n\
                 Widget$new <- new_widget"
            ),
            "{output}"
        );
        assert_eq!(output.matches("new.env(").count(), 1, "{output}");
    }
}

/// An S3 block of `Widget` that infers `from_value` as its constructor, with
/// its `demoted` rendering (no constructor, the environment in the env part),
/// as [`inferring_block`].
fn s3_inferring_block() -> ClassBlockEntry {
    let mut demoted = s3_widget_block();
    demoted.constructor_candidates = &["from_value"];
    let mut block = s3_constructor_block(10);
    block.constructor = "from_value";
    block.constructor_inferred = true;
    block.constructor_candidates = &["from_value"];
    block.defines = &["the inferred constructor `from_value`"];
    block.demoted = Some(Box::leak(Box::new(demoted)));
    block
}

/// The constructor is decided across the type's blocks (#1776), and the
/// environment with it: a lone inferred constructor writes it, and so does a
/// constructor declared in another block, the definer, whose environment is
/// written once, also when a trait impl writes into it.
#[test]
fn class_env_follows_the_resolved_constructor() {
    let lone = merged_with(&[s3_inferring_block()], &[]);
    assert_eq!(lone.matches("new.env(").count(), 1, "{lone}");

    for namespaces in [&[][..], &[WIDGET_NAMESPACE][..]] {
        let mut declared = s3_constructor_block(30);
        declared.tail =
            "\nWidget <- new.env(parent = emptyenv()) # new\n\nWidget$new <- new_widget\n\n";
        let output = merged_with(&[s3_inferring_block(), declared], namespaces);
        assert!(
            output.contains("Widget <- new.env(parent = emptyenv()) # new"),
            "{output}"
        );
        assert_eq!(output.matches("new.env(").count(), 1, "{output}");
    }
}

/// Trait namespaces are matched by `core::any::type_name`: a trait impl on
/// another type of the same name keeps nothing here.
#[test]
fn class_env_trait_namespaces_match_the_type_path() {
    let output = merged_with(
        &[s3_widget_block()],
        &[TraitImplEntry {
            type_path: other_widget_path,
            ..WIDGET_NAMESPACE
        }],
    );
    assert!(!output.contains("new.env("), "{output}");
    assert!(!output.contains("@export"), "{output}");
}

/// A vctrs class binds nothing in its environment itself, not even with a
/// constructor (`new_widget()` is a function of its own): the environment
/// is written only for a trait namespace (#2289).
#[test]
fn vctrs_class_env_is_kept_only_for_a_trait_namespace() {
    for constructor in [false, true] {
        let dropped = merged_with(&[vctrs_widget_block(constructor)], &[]);
        assert!(!dropped.contains("new.env("), "{dropped}");
        assert!(!dropped.contains("@export"), "{dropped}");

        let kept = merged_with(&[vctrs_widget_block(constructor)], &[WIDGET_NAMESPACE]);
        assert!(
            kept.contains(
                "widget_total <- function(x) 1\n\n\
                 #' @rdname Widget\n\
                 #' @export\n\
                 Widget <- new.env(parent = emptyenv())"
            ),
            "{kept}"
        );
    }
}

/// An S3 class without a constructor that the package names and builds
/// itself (`class = "widget_rec"`), as the macro emits it: a docs-only class
/// block, a method, and the class environment, named by the class, as its
/// `env` part.
fn renamed_s3_widget_block(class_docs: &'static str) -> ClassBlockEntry {
    let mut block = widget_block(
        10,
        "\n.__MX_CLASS_DOCS_ONLY__\n\
         .__MX_CLASS_DEFAULT__#' @title widget_rec S3 Class\n\
         .__MX_CLASS_DEFAULT__#' @name widget_rec\n\
         .__MX_CLASS_DOCS__\n.__MX_CLASS_DOC_LINES__\nNULL\n\n",
        "\nsize.widget_rec <- function(x, ...) 1\n\n",
    );
    block.class.r_class_name = "widget_rec";
    block.settings = "s3, class = \"widget_rec\"";
    block.class_docs = class_docs;
    block.env =
        "\n#' @rdname widget_rec\n#' @export\nwidget_rec <- new.env(parent = emptyenv())\n\n";
    block
}

/// A readers-only impl of a class the package names and builds itself
/// binds no `widget_rec`, so the package's own constructor of that name is
/// the only one, and with docs that say nothing it adds no page (#1918).
#[test]
fn renamed_class_env_without_a_trait_namespace_is_dropped() {
    assert_eq!(
        merged_with(&[renamed_s3_widget_block("\n\n")], &[]),
        "# Generated from Rust impl `Widget` (lib.rs:10:6)\n\
         size.widget_rec <- function(x, ...) 1\n"
    );
    let documented = merged_with(
        &[renamed_s3_widget_block(
            "\n#' @description Records the package builds.\n",
        )],
        &[],
    );
    assert!(documented.contains("#' @name widget_rec\n"), "{documented}");
    assert!(!documented.contains("new.env("), "{documented}");
    assert!(!documented.contains("@export"), "{documented}");
}

/// A trait impl writing `widget_rec$Trait` keeps the environment, named by
/// the class, and the class block, whose page documents it, even when the
/// impl docs say nothing (#2289).
#[test]
fn renamed_class_env_with_a_trait_namespace_is_kept_with_its_page() {
    let output = merged_with(&[renamed_s3_widget_block("\n\n")], &[WIDGET_NAMESPACE]);
    assert!(
        output.contains("#' @title widget_rec S3 Class\n#' @name widget_rec\nNULL\n"),
        "{output}"
    );
    assert!(
        output.contains(
            "size.widget_rec <- function(x, ...) 1\n\n\
             #' @rdname widget_rec\n\
             #' @export\n\
             widget_rec <- new.env(parent = emptyenv())"
        ),
        "{output}"
    );
}

// endregion

/// The `WrapAs*` and trait-impl form (#2265, #2266): a registered class
/// gives its R name whatever its system; a type with no impl block keeps its
/// Rust name, quietly.
#[test]
fn or_bare_resolves_renames_and_keeps_unregistered_names() {
    let entries = [
        ClassNameEntry {
            rust_type: "EngineS3",
            r_class_name: "engine",
            class_system: "s3",
            field_syntax: false,
            read_only_fields: false,
        },
        ClassNameEntry {
            rust_type: "BoardR6",
            r_class_name: "Board",
            class_system: "r6",
            field_syntax: false,
            read_only_fields: false,
        },
    ];
    let input = "structure(.val, class = \".__MX_CLASS_REF_OR_BARE_EngineS3__\")\n\
                 print..__MX_CLASS_REF_OR_BARE_EngineS3__ <- function(x, ...) x\n\
                 .__MX_CLASS_REF_OR_BARE_EngineS3__$Trait <- new.env(parent = emptyenv())\n\
                 structure(.val, class = \".__MX_CLASS_REF_OR_BARE_BoardR6__\")\n\
                 structure(.val, class = \".__MX_CLASS_REF_OR_BARE_Unregistered__\")";
    assert_eq!(
        resolve_refs(input, &entries),
        "structure(.val, class = \"engine\")\n\
         print.engine <- function(x, ...) x\n\
         engine$Trait <- new.env(parent = emptyenv())\n\
         structure(.val, class = \"Board\")\n\
         structure(.val, class = \"Unregistered\")"
    );
}

/// The three forms side by side: each takes its own fallback on a miss, and
/// a malformed placeholder is written back whole.
#[test]
fn class_ref_forms_resolve_independently() {
    let entries = [ClassNameEntry {
        rust_type: "Point",
        r_class_name: "point",
        class_system: "s3",
        field_syntax: false,
        read_only_fields: false,
    }];
    assert_eq!(
        resolve_refs(
            ".__MX_CLASS_REF_Point__ .__MX_CLASS_REF_OR_BARE_Point__ .__MX_CLASS_REF_OR_ANY_Point__",
            &entries
        ),
        "point point S7::class_any"
    );
    assert_eq!(
        resolve_refs(
            ".__MX_CLASS_REF_Gone__ .__MX_CLASS_REF_OR_BARE_Gone__ .__MX_CLASS_REF_OR_ANY_Gone__",
            &entries
        ),
        "Gone Gone S7::class_any"
    );
    assert_eq!(
        resolve_refs("x <- .__MX_CLASS_REF_OR_BARE_Point", &entries),
        "x <- .__MX_CLASS_REF_OR_BARE_Point"
    );
}

/// The names a trait impl builds from its class (#2285) embed the quiet
/// placeholder for S4 and S7 flat statics and consts, an operator member
/// quoted as one symbol, the S7 shortcuts, the S7 class variable and their
/// prose. Each takes the registered R name, or the Rust name on a
/// miss, and the rest of the name is kept.
#[test]
fn class_names_resolve_inside_generated_names() {
    let entries = [ClassNameEntry {
        rust_type: "RustPoint",
        r_class_name: "Point",
        class_system: "s7",
        field_syntax: false,
        read_only_fields: false,
    }];
    const P: &str = ".__MX_CLASS_REF_OR_BARE_RustPoint__";
    let input = format!(
        "#' Static trait method Area::unit() for {P}\n\
         #' @name {P}_Area_unit\n\
         {P}_Area_unit <- function() {{\n\
         `{P}_Area_[[` <- function() {{\n\
         .s7_class_{P} <- .__MX_CLASS_REF_RustPoint__\n\
         #' @param .mx_self A `{P}` object.\n\
         {P}_area <- function(.mx_self, ...) {{\n\
         #' @name {P}_Area_MAX\n\
         {P}_Area_MAX <- function() {{"
    );
    let expected = "#' Static trait method Area::unit() for Point\n\
                    #' @name Point_Area_unit\n\
                    Point_Area_unit <- function() {\n\
                    `Point_Area_[[` <- function() {\n\
                    .s7_class_Point <- Point\n\
                    #' @param .mx_self A `Point` object.\n\
                    Point_area <- function(.mx_self, ...) {\n\
                    #' @name Point_Area_MAX\n\
                    Point_Area_MAX <- function() {";
    assert_eq!(resolve_refs(&input, &entries), expected);
    // A type no impl block registers keeps its Rust name, quietly.
    assert_eq!(
        resolve_refs(&input, &[]),
        expected.replace("Point", "RustPoint")
    );
}

/// A name a trait impl builds from a renamed class can now be one the class's
/// own impl block binds under the R name (#2285): an S7 trait shortcut
/// `Point_area` next to the class's static or shortcut `area`, an S4 or S7
/// trait static next to a class static `Area_unit`, a trait shortcut next to a
/// sidecar accessor. Resolved as the writer does, then scanned: the second
/// definition is refused, with both members named, not written over the first.
#[test]
fn trait_names_built_from_a_renamed_class_collide_with_its_members() {
    let entries = [ClassNameEntry {
        rust_type: "RustPoint",
        r_class_name: "Point",
        class_system: "s7",
        field_syntax: false,
        read_only_fields: false,
    }];
    const P: &str = ".__MX_CLASS_REF_OR_BARE_RustPoint__";
    let class = "# Generated from Rust impl `RustPoint` (point.rs:10:6)\n\
                 Point <- S7::new_class(\"Point\")\n\
                 # RustPoint::area (point.rs:12:12)\n\
                 Point_area <- function(.mx_self, ...) {\n\
                 }\n\
                 # RustPoint::Area_unit (point.rs:15:12)\n\
                 Point_Area_unit <- function() {\n\
                 }\n";
    for (trait_part, name, class_member, trait_member) in [
        (
            format!("# Area::area\n{P}_area <- function(.mx_self, ...) {{\n}}\n"),
            "Point_area",
            "function from `RustPoint::area` (point.rs:12:12) in Rust impl `RustPoint` \
             (point.rs:10:6)",
            "function from `Area::area` in Rust impl `Area` for `RustPoint` (point.rs:20:6)",
        ),
        (
            format!("# Area::unit\n{P}_Area_unit <- function() {{\n}}\n"),
            "Point_Area_unit",
            "function from `RustPoint::Area_unit` (point.rs:15:12) in Rust impl `RustPoint` \
             (point.rs:10:6)",
            "function from `Area::unit` in Rust impl `Area` for `RustPoint` (point.rs:20:6)",
        ),
    ] {
        let content = format!(
            "{class}# Generated from Rust impl `Area` for `RustPoint` (point.rs:20:6)\n\
             {trait_part}"
        );
        let resolved = resolve_refs(&content, &entries);
        let error = detect_duplicate_wrapper_defs(&resolved, &std::collections::HashMap::new())
            .expect_err("the trait's name is the class member's");
        assert!(error.contains(&format!("`{name}`")), "{error}");
        assert!(error.contains(class_member), "{error}");
        assert!(error.contains(trait_member), "{error}");
        assert!(error.contains("rename the trait method"), "{error}");
        // Before the rename the names differed, and still do on a miss.
        let unrenamed = resolve_refs(&content, &[]);
        assert!(
            detect_duplicate_wrapper_defs(&unrenamed, &std::collections::HashMap::new()).is_ok(),
            "{unrenamed}"
        );
    }

    // A trait shortcut on a sidecar accessor's name names the field.
    let content = format!(
        "# Generated from Rust source (point.rs:4:5)\n\
         # Wraps sidecar field `x` on Rust type `RustPoint` via `C_get` and `C_set`.\n\
         Point_get_x <- function(x) .Call(C_get, x)\n\
         # Generated from Rust impl `Area` for `RustPoint` (point.rs:20:6)\n\
         # Area::get_x\n\
         {P}_get_x <- function(.mx_self, ...) {{\n}}\n"
    );
    let map = accessor_map(
        &[SidecarPropEntry {
            rust_type: "RustPoint",
            field_name: "x",
            prop_doc: "",
            read_only: false,
        }],
        &entries,
    );
    let error = detect_duplicate_wrapper_defs(&resolve_refs(&content, &entries), &map)
        .expect_err("the shortcut is the accessor's name");
    assert!(error.contains("`Point_get_x`"), "{error}");
    assert!(error.contains("sidecar field `x`"), "{error}");
    assert!(
        error.contains("`Area::get_x` in Rust impl `Area` for `RustPoint` (point.rs:20:6)"),
        "{error}"
    );
}

/// A member line attributes the functions after it to that member, up to the
/// next member line or fragment header; a class or namespace object stays
/// the fragment's, and other comments are no member lines.
#[test]
fn wrapper_names_attribute_definitions_to_their_member() {
    let content = "# Generated from Rust impl `Foo` (foo.rs:1:6)\n\
                   Foo <- S7::new_class(\"Foo\")\n\
                   # Foo::get (foo.rs:3:12)\n\
                   #' @export\n\
                   Foo_get <- function(.mx_self, ...) {\n\
                   }\n\
                   # Note: a comment, not a member\n\
                   Foo_more <- function() {\n\
                   }\n\
                   .Foo__env <- new.env(parent = emptyenv())\n\
                   # Generated from Rust impl `Bar` for `Foo` (foo.rs:9:6)\n\
                   Foo_first <- function() {\n\
                   }\n\
                   # Bar::make\n\
                   Foo_Bar_make <- function() {\n\
                   }\n";
    let names: Vec<(&str, String)> = wrapper_definitions(content)
        .names
        .into_iter()
        .map(|n| (n.name, n.producer.to_string()))
        .collect();
    let class = "Rust impl `Foo` (foo.rs:1:6)";
    let get = format!("`Foo::get` (foo.rs:3:12) in {class}");
    let trait_impl = "Rust impl `Bar` for `Foo` (foo.rs:9:6)";
    assert_eq!(
        names,
        [
            ("Foo", class.to_string()),
            ("Foo_get", get.clone()),
            ("Foo_more", get),
            (".Foo__env", class.to_string()),
            ("Foo_first", trait_impl.to_string()),
            ("Foo_Bar_make", format!("`Bar::make` in {trait_impl}")),
        ]
    );
    for line in ["# Foo::get (foo.rs:3:12)", "# Bar::make", "# Foo::get"] {
        assert!(member_line(line).is_some(), "{line}");
    }
    for line in [
        "# Note: Foo::get",
        "# S7 trait methods for Foo implementing Bar",
        "# Foo::get extra",
        "#' Foo::get",
        "  # Foo::get (foo.rs:3:12)",
        "# ::get",
        "# Foo::",
    ] {
        assert!(member_line(line).is_none(), "{line}");
    }
}

#[test]
fn field_sections_select_only_the_enabled_paths() {
    let input = "read\n.__MX_IF_LIVE__\nlive\n.__MX_END__\nend\n";
    assert_eq!(resolve_field_sections(input, false), "read\nend\n");
    assert_eq!(resolve_field_sections(input, true), "read\nlive\nend\n");
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn package_calls_respect_lexical_and_author_boundaries() {
    let file = HandWrittenFile {
        name: "R/helpers.R".into(),
        text: String::new(),
        bindings: Some(vec!["match".into(), "length".into(), "environment".into()]),
    };
    let body = concat!(
        "inherits <- function(x) x\n",
        "f <- function(x) { # match(x)\n",
        "  inherits(x, 'length(x)'); obj$match(x); base::match(x); \u{1f}match(x)\n",
        "  length(x); match(x, y); environment()\n}"
    );
    assert_eq!(
        qualify_package_calls(body.to_owned(), &[file]),
        concat!(
            "inherits <- function(x) x\n",
            "f <- function(x) { # match(x)\n",
            "  base::inherits(x, 'length(x)'); obj$match(x); base::match(x); match(x)\n",
            "  base::length(x); base::match(x, y); base::environment()\n}"
        )
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn package_bindings_cannot_replace_preamble_and_dots_calls() {
    let file = HandWrittenFile {
        name: "R/helpers.R".into(),
        text: String::new(),
        bindings: Some(
            ["call", "sort", "sys.frames", "...length", "...names"]
                .map(String::from)
                .to_vec(),
        ),
    };
    let body = "call(sort(sys.frames()), ...length(), ...names())";
    assert_eq!(
        qualify_package_calls(body.to_owned(), &[file]),
        "base::call(base::sort(base::sys.frames()), base::...length(), base::...names())"
    );
}
