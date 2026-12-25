use super::*;
use crate::r_wrapper_builder::{CallAttribution, DotCallBuilder, RArgumentBuilder};
use quote::ToTokens;

fn formals(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| name.to_string()).collect()
}

fn qualify(text: &str, names: &[&str]) -> String {
    qualify_shadowed_calls(text, &formals(names)).into_owned()
}

fn parse_inputs(s: &str) -> syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma> {
    let signature: syn::Signature = syn::parse_str(&format!("fn f({s})")).unwrap();
    signature.inputs
}

/// The attributes of a `match_arg` parameter `name` of type `ty`, classified
/// the way the parser does it.
fn choice_attrs(name: &str, ty: &str) -> crate::miniextendr_fn::ParamAttrs {
    let mut attrs = crate::miniextendr_fn::ParamAttrs {
        match_arg: true,
        ..Default::default()
    };
    let ty: syn::Type = syn::parse_str(ty).unwrap();
    crate::miniextendr_fn::classify_choice_param(&mut attrs, name, &ty, false).unwrap();
    attrs
}

#[test]
fn refers_to_finds_variable_uses_only() {
    assert!(refers_to("stopifnot(k > 0)", "k"));
    assert!(refers_to("x <- k\n", "k"));
    assert!(refers_to("f(x == k)", "k"));
    assert!(!refers_to("stopifnot(kk > 0, k2 > 0)", "k"));
    assert!(!refers_to("message(\"k is wrong\") # k", "k"));
    assert!(!refers_to("obj$k + obj@k + pkg::k", "k"));
    assert!(!refers_to("f(k = 1)", "k"));
}

// region: the pass

#[test]
fn no_collision_returns_the_text_unchanged() {
    let text = "f <- function(x, n) {\n  if (!isTRUE(length(x) == 1L)) stop(\"x\")\n  c(x, n)\n}";
    let out = qualify_shadowed_calls(text, &formals(&["x", "n"]));
    assert!(matches!(out, Cow::Borrowed(_)));
    assert_eq!(out, text);
    // A colliding formal that the text never calls allocates nothing either.
    let out = qualify_shadowed_calls("f <- function(length) length", &formals(&["length"]));
    assert!(matches!(out, Cow::Borrowed(_)));
}

#[test]
fn colliding_calls_are_qualified() {
    assert_eq!(qualify("length(x)", &["length"]), "base::length(x)");
    assert_eq!(qualify("length (x)", &["length"]), "base::length (x)");
    assert_eq!(
        qualify("isTRUE(length(x) == 1L) && length(y)", &["length"]),
        "isTRUE(base::length(x) == 1L) && base::length(y)"
    );
    // Only the names that collide.
    assert_eq!(
        qualify("c(length(x), list(y))", &["length", "list", "x"]),
        "c(base::length(x), base::list(y))"
    );
}

#[test]
fn non_calls_and_other_names_are_left_alone() {
    for text in [
        "base::length(x)",
        "base:::length(x)",
        "self$length(x)",
        "self$ length(x)",
        "obj@length(x)",
        "length.MyClass(x)",
        "xlength(x)",
        "x_length(x)",
        "ålength(x)",
        "\"length(x)\"",
        "'length(x)'",
        "\"a \\\" length(x)\"",
        "r\"(length(x))\"",
        "R\"[length(x)]\"",
        "r\"-{length(x) }\" }-\"",
        "r'(length(x))'",
        "# length(x)",
        "#' @examples length(x)",
        "`length`(x)",
        "length <- 2",
        "f(length = 2)",
        "function(length) NULL",
        "x %length% y",
        "1length(x)",
    ] {
        assert_eq!(qualify(text, &["length"]), text, "{text}");
    }
    // Text after a skipped region is still lexed.
    assert_eq!(
        qualify("\"(\" # length(\nlength(x)", &["length"]),
        "\"(\" # length(\nbase::length(x)"
    );
    assert_eq!(
        qualify("r\"(x)\"; length(x)", &["length"]),
        "r\"(x)\"; base::length(x)"
    );
}

#[test]
fn replacement_calls_are_qualified() {
    assert_eq!(
        qualify("class(x) <- \"a\"", &["class"]),
        "base::class(x) <- \"a\""
    );
    assert_eq!(
        qualify("names(x) <- nm", &["names"]),
        "base::names(x) <- nm"
    );
}

#[test]
fn choices_placeholder_counts_as_a_call_to_c() {
    let placeholder = crate::match_arg_keys::choices_placeholder("C_f", "mode");
    let text = format!(
        "f <- function(mode = {placeholder}, c) {{\n  mode <- .miniextendr_match_arg(mode, {placeholder}, \"mode\")\n}}"
    );
    assert_eq!(
        qualify(&text, &["mode", "c"]),
        format!(
            "f <- function(mode = base::{placeholder}, c) {{\n  mode <- .miniextendr_match_arg(mode, base::{placeholder}, \"mode\")\n}}"
        )
    );
    assert_eq!(qualify(&text, &["mode"]), text);
}

/// The aliases placeholder is left alone, even beside a formal named `c`:
/// the wrapper writer replaces `, <placeholder>` whole (with `base::c(...)`
/// spelled out, or nothing), so a `base::` in front of it would survive as
/// `"mode", base::)` (#1843).
#[test]
fn aliases_placeholder_is_not_qualified() {
    let choices = crate::match_arg_keys::choices_placeholder("C_f", "mode");
    let aliases = crate::match_arg_keys::aliases_placeholder("C_f", "mode");
    let text = format!(
        "f <- function(mode = {choices}, c) {{\n  mode <- .miniextendr_match_arg(mode, {choices}, \"mode\", {aliases})\n}}"
    );
    let out = qualify(&text, &["mode", "c"]);
    assert!(out.contains(&format!("\"mode\", {aliases})")), "{out}");
    assert!(!out.contains(&format!("base::{aliases}")), "{out}");
}

// endregion

// region: one test per generated site

#[test]
fn type_guards_call_the_base_length() {
    let inputs = parse_inputs("overwrite: bool, length: f64");
    let guards = crate::r_preconditions::build_precondition_checks(
        &inputs,
        &Default::default(),
        &Default::default(),
    )
    .guards(None)
    .join("\n");
    let out = qualify(&guards, &["overwrite", "length"]);
    assert_eq!(
        out,
        "if (!is.logical(overwrite)) .miniextendr_arg_error(\"overwrite\", \"must be logical\")\n\
         if (!isTRUE(base::length(overwrite) == 1L)) .miniextendr_arg_error(\"overwrite\", \"must have length 1\")\n\
         if (!is.double(length)) .miniextendr_arg_error(\"length\", \"must be double\")\n\
         if (!isTRUE(base::length(length) == 1L)) .miniextendr_arg_error(\"length\", \"must have length 1\")"
    );
}

#[test]
fn choice_formal_default_calls_the_base_c() {
    let attrs = choice_attrs("mode", "Mode");
    let choices = "c(\"fast\", \"slow\")";
    let text = format!(
        "function(mode = {}, c) {{\n  {}\n}}",
        attrs.choice_formal(choices).unwrap(),
        CallAttribution::Wrapper.match_arg_statement("mode", choices, None, &attrs)
    );
    assert_eq!(
        qualify(&text, &["mode", "c"]),
        "function(mode = base::c(\"fast\", \"slow\"), c) {\n  \
         mode <- .miniextendr_match_arg(mode, base::c(\"fast\", \"slow\"), \"mode\")\n}"
    );
}

#[test]
fn missing_forwarding_calls_the_base_missing_and_quote() {
    let inputs = parse_inputs("x: Missing<f64>, missing: Missing<SEXP>, quote: Missing<SEXP>");
    let call = DotCallBuilder::new("C_f")
        .with_args(&RArgumentBuilder::new(&inputs).build_call_args_vec())
        .build();
    assert_eq!(
        qualify(&call, &["x", "missing", "quote"]),
        ".Call(C_f, .call = sys.call(), \
         if (base::missing(x)) base::quote(expr=) else x, \
         if (base::missing(missing)) base::quote(expr=) else missing, \
         if (base::missing(quote)) base::quote(expr=) else quote)"
    );
}

#[test]
fn condition_check_after_call_uses_the_base_functions() {
    let check = crate::method_return_builder::condition_check_lines("").join("\n");
    assert_eq!(
        qualify(&check, &["attr", "inherits", "isTRUE", "return"]),
        "if (base::inherits(.val, \"rust_condition_value\") && \
         base::isTRUE(base::attr(.val, \"__rust_condition__\"))) \
         base::return(.miniextendr_raise_condition(.val, sys.call()))"
    );
}

#[test]
fn dots_forwarding_calls_the_base_list() {
    let inputs = parse_inputs("list: Missing<SEXP>, _dots: &Dots");
    let call = DotCallBuilder::new("C_f")
        .with_args(&RArgumentBuilder::new(&inputs).build_call_args_vec())
        .build();
    assert_eq!(
        qualify(&call, &["list"]),
        ".Call(C_f, .call = sys.call(), \
         if (missing(list)) quote(expr=) else list, base::list(...))"
    );
}

/// A standalone wrapper with `length` and `c` formals, assembled from the
/// builders the generator uses, after the pass.
#[test]
fn snapshot_shadowed_formals() {
    let inputs = parse_inputs("overwrite: bool, length: f64, mode: Mode, c: Missing<SEXP>");
    let placeholder = crate::match_arg_keys::choices_placeholder("C_shadowed", "mode");
    let r_formals = RArgumentBuilder::new(&inputs)
        .with_defaults(
            [
                ("overwrite".to_string(), "FALSE".to_string()),
                ("mode".to_string(), placeholder.clone()),
            ]
            .into(),
        )
        .build_formals();
    let mut body = crate::r_preconditions::build_precondition_checks(
        &inputs,
        &["mode".to_string()].into(),
        &Default::default(),
    )
    .guards(None);
    body.push(CallAttribution::Wrapper.match_arg_statement(
        "mode",
        &placeholder,
        Some(&crate::match_arg_keys::aliases_placeholder(
            "C_shadowed",
            "mode",
        )),
        &choice_attrs("mode", "Mode"),
    ));
    body.push(format!(
        ".val <- {}",
        DotCallBuilder::new("C_shadowed")
            .with_args(&RArgumentBuilder::new(&inputs).build_call_args_vec())
            .build()
    ));
    body.extend(crate::method_return_builder::condition_check_lines(""));
    body.push(".val".to_string());
    let wrapper = format!(
        "#' @param length Length, `length(x)` in the docs is left alone.\n\
         shadowed <- function({r_formals}) {{\n  {}\n}}",
        body.join("\n  ")
    );
    let names = formal_names([(&inputs, Default::default())]);
    insta::assert_snapshot!(qualify_shadowed_calls(&wrapper, &names));
}

// endregion

// region: formals

#[test]
fn formal_names_pool_signatures_and_skip_receivers_and_dots() {
    let method = parse_inputs("&self, _length: f64, r#c: i32, dots: &Dots");
    let other = parse_inputs("list: i32");
    assert_eq!(
        formal_names([(&method, Default::default()), (&other, Default::default())]),
        formals(&["c", "length", "list"])
    );
    // The dots are skipped wherever they sit; the formal after them counts.
    let mid_dots = parse_inputs("&self, n: i32, rest: &Dots, r#c: bool");
    assert_eq!(
        formal_names([(&mid_dots, Default::default())]),
        formals(&["c", "n"])
    );
}

/// A declared formal (#1842) is the name that counts, dotted or not, and a
/// dotted base callee it shadows is qualified like an undotted one.
#[test]
fn declared_formals_are_the_names_that_shadow() {
    let inputs = parse_inputs("fml_is_null: i32, fml_length: i32, x: i32");
    let parsed: crate::miniextendr_fn::MiniextendrFunctionParsed = syn::parse2(quote::quote! {
        fn f(
            #[miniextendr(r_name = "is.null")] fml_is_null: i32,
            #[miniextendr(r_name = "length")] fml_length: i32,
            x: i32,
        ) {}
    })
    .unwrap();
    let names = formal_names([(&inputs, parsed.formals())]);
    assert_eq!(names, formals(&["is.null", "length", "x"]));
    assert_eq!(
        qualify_shadowed_calls("if (is.null(x)) length(x) else is.null.x(x)", &names),
        "if (base::is.null(x)) base::length(x) else is.null.x(x)"
    );
}

/// An undeclared formal comes from a Rust identifier through
/// `normalize_r_arg_string`, which never produces a `.`; only a declared
/// `r_name` (#1842) has one.
#[test]
fn normalized_formals_never_contain_a_dot() {
    for rust in ["_x", "__x", "_", "x_y", "__"] {
        let formal = crate::r_wrapper_builder::normalize_r_arg_string(rust);
        assert!(!formal.contains('.'), "{rust} -> {formal}");
    }
    for rust in ["r#type", "r#in", "_r"] {
        let ident: syn::Ident = syn::parse_str(rust).unwrap();
        let formal =
            crate::r_wrapper_builder::normalize_r_arg_string(&crate::naming::ident_name(&ident));
        assert!(!formal.contains('.'), "{rust} -> {formal}");
    }
}

// endregion

// region: drift

/// Keywords that look like calls.
const KEYWORDS: &[&str] = &["function", "if", "for", "while", "repeat"];

/// The text that goes through the pass: every macro snapshot of generated
/// wrapper text (minus the insta front matter), and the segments of the
/// tracked cross-package wrapper files that the `#[miniextendr]` fn, impl and
/// trait impl generators wrote. The registry preamble and the derive segments
/// are not processed, so they are left out.
fn processed_text() -> Vec<(String, String)> {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let mut out = Vec::new();
    for dir in [
        "src/snapshots",
        "src/miniextendr_impl/snapshots",
        "src/r_wrapper_builder/snapshots",
    ] {
        let dir = std::path::Path::new(manifest).join(dir);
        let mut paths: Vec<_> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "snap"))
            .collect();
        paths.sort();
        for path in paths {
            let snap = std::fs::read_to_string(&path).unwrap();
            let body = snap
                .match_indices("---\n")
                .nth(1)
                .map_or(snap.as_str(), |(n, m)| &snap[n + m.len()..]);
            out.push((path.display().to_string(), body.to_string()));
        }
    }
    for file in [
        "../tests/cross-package/producer.pkg/R/producer.pkg-wrappers.R",
        "../tests/cross-package/consumer.pkg/R/consumer.pkg-wrappers.R",
    ] {
        let path = std::path::Path::new(manifest).join(file);
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut segment: Option<String> = None;
        for line in text.lines() {
            let starts = line.starts_with("# Generated from Rust fn ")
                || line.starts_with("# Generated from Rust impl ")
                || line.starts_with("# Generated by #[miniextendr] impl ");
            let ends = starts || line.starts_with("# Generated ") || line == "# nocov end";
            if ends && let Some(done) = segment.take() {
                out.push((path.display().to_string(), done));
            }
            if starts {
                segment = Some(String::new());
            }
            if let Some(segment) = segment.as_mut() {
                segment.push_str(line);
                segment.push('\n');
            }
        }
        assert!(segment.is_none(), "{}: no `# nocov end`", path.display());
    }
    out
}

/// Every name that processed text calls without a namespace is a
/// [`BASE_CALLEES`] entry, a keyword, a name the same segment binds with `<-`,
/// or a framework name no formal can take (a declared one is refused,
/// `declared_formal_problem`; an undeclared one has no `.`). A new unqualified
/// callee in generated code fails here until it is added to the table, so a
/// formal of that name cannot shadow it unnoticed.
#[test]
fn generated_callees_are_listed() {
    let mut unlisted = Vec::new();
    let mut listed_seen = BTreeSet::new();
    for (origin, text) in processed_text() {
        let idents = identifiers(&text);
        let bound: BTreeSet<&str> = idents
            .iter()
            .filter(|ident| {
                let rest = text[ident.end..].trim_start_matches([' ', '\t']);
                rest.starts_with("<-") || rest.starts_with("<<-")
            })
            .map(|ident| &text[ident.clone()])
            .collect();
        for ident in &idents {
            let name = &text[ident.clone()];
            if !is_call(&text, ident.end) || is_accessed(&text, ident.start) {
                continue;
            }
            // `.miniextendr_arg_error(`, `.mx_self$f(`, a match_arg placeholder:
            // no formal is named so.
            if name.contains('.')
                && crate::r_wrapper_builder::declared_formal_problem(name).is_some()
            {
                continue;
            }
            if BASE_CALLEES.contains(&name) {
                listed_seen.insert(name.to_string());
                continue;
            }
            if KEYWORDS.contains(&name) || bound.contains(name) {
                continue;
            }
            unlisted.push(format!("{origin}: `{name}(`"));
        }
    }
    // The inputs hold real wrapper text: the guards, the check after
    // `.Call()`, forwarding and class construction all show up.
    for core in [
        "isTRUE", "length", "inherits", "attr", "return", "missing", "list", "c",
    ] {
        assert!(
            listed_seen.contains(core),
            "no `{core}(` in the processed text"
        );
    }
    unlisted.sort();
    unlisted.dedup();
    assert!(
        unlisted.is_empty(),
        "generated wrapper text calls names missing from BASE_CALLEES:\n{}",
        unlisted.join("\n")
    );
}

/// Sorted and unique, and every entry a name a formal can have: a callee no
/// formal can take never needs qualifying.
#[test]
fn base_callees_are_sorted_unique_and_formal_names() {
    let mut sorted = BASE_CALLEES.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted, BASE_CALLEES);
    for name in BASE_CALLEES {
        assert_eq!(
            crate::r_wrapper_builder::declared_formal_problem(name),
            None,
            "`{name}`"
        );
    }
}

// endregion

/// The R text of an expansion's string literals that define functions.
fn r_text(tokens: proc_macro2::TokenStream, out: &mut Vec<String>) {
    for token in tokens {
        match token {
            proc_macro2::TokenTree::Group(group) => r_text(group.stream(), out),
            proc_macro2::TokenTree::Literal(literal) => {
                if let Ok(text) = syn::parse2::<syn::LitStr>(literal.into_token_stream())
                    && text.value().contains("<- function(")
                {
                    out.push(text.value());
                }
            }
            _ => {}
        }
    }
}

/// The tokens [`undotted_locals`] needs: identifiers, `<-` and `<<-`,
/// strings, numbers, brackets, commas, line ends and the access operators.
/// Comments and the rest are left out.
fn scope_tokens(text: &str) -> Vec<&str> {
    let mut idents = identifiers(text).into_iter().peekable();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(c) = text[i..].chars().next() {
        if let Some(ident) = idents.next_if(|ident| ident.start == i) {
            out.push(&text[ident.clone()]);
            i = ident.end;
            continue;
        }
        let len = match c {
            '"' | '\'' | '`' => quoted_end(text, i, c) - i,
            '#' => text[i..].find('\n').unwrap_or(text.len() - i),
            '%' => infix_end(text, i) - i,
            c if c.is_ascii_digit() => ident_end(text, i) - i,
            '<' if text[i..].starts_with("<<-") => 3,
            '<' if text[i..].starts_with("<-") => 2,
            c => c.len_utf8(),
        };
        if matches!(
            c,
            '"' | '\'' | '<' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | '\n' | '$' | '@' | ':'
        ) || c.is_ascii_digit()
        {
            out.push(&text[i..i + len]);
        }
        i += len;
    }
    out
}

/// The names that a function in the generated `text` assigns, or loops over,
/// that neither start with a `.` nor are a formal of a function around the
/// assignment.
fn undotted_locals(text: &str) -> Vec<String> {
    /// An open bracket, or the body of a function with its formals.
    enum Open<'t> {
        Bracket,
        Braced(BTreeSet<&'t str>),
        /// A body without braces, up to the line's end or the comma or
        /// bracket that ends the argument it is in.
        Expression(BTreeSet<&'t str>),
    }
    let tokens = scope_tokens(text);
    let mut open: Vec<Open> = Vec::new();
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let token = tokens[i];
        i += 1;
        if matches!(token, ")" | "]" | "}" | "," | "\n") {
            while matches!(open.last(), Some(Open::Expression(_))) {
                open.pop();
            }
        }
        match token {
            "function" if tokens.get(i) == Some(&"(") => {
                let mut formals = BTreeSet::new();
                let mut depth = 0;
                let mut previous = "";
                while let Some(&token) = tokens.get(i) {
                    i += 1;
                    match token {
                        "\n" => continue,
                        "(" | "[" | "{" => depth += 1,
                        ")" | "]" | "}" => depth -= 1,
                        "," => {}
                        name if depth == 1 && matches!(previous, "(" | ",") => {
                            formals.insert(name);
                        }
                        _ => {}
                    }
                    previous = token;
                    if depth == 0 {
                        break;
                    }
                }
                while tokens.get(i) == Some(&"\n") {
                    i += 1;
                }
                if tokens.get(i) == Some(&"{") {
                    i += 1;
                    open.push(Open::Braced(formals));
                } else {
                    open.push(Open::Expression(formals));
                }
            }
            "(" | "[" | "{" => open.push(Open::Bracket),
            ")" | "]" | "}" => {
                open.pop();
            }
            name => {
                let assigned = matches!(tokens.get(i), Some(&"<-" | &"<<-"))
                    && !(i > 1 && matches!(tokens[i - 2], "$" | "@" | ":"));
                let looped = i > 2 && tokens[i - 2] == "(" && tokens[i - 3] == "for";
                if !(assigned || looped)
                    || name.starts_with('.')
                    || !name.starts_with(char::is_alphabetic)
                {
                    continue;
                }
                let mut functions = open
                    .iter()
                    .filter_map(|frame| match frame {
                        Open::Bracket => None,
                        Open::Braced(formals) | Open::Expression(formals) => Some(formals),
                    })
                    .peekable();
                if functions.peek().is_some() && !functions.any(|formals| formals.contains(name)) {
                    out.push(name.to_string());
                }
            }
        }
    }
    out
}

#[test]
fn undotted_locals_finds_only_locals() {
    let found = |text| undotted_locals(text);
    assert_eq!(
        found("f <- function(x) {\n  data <- x\n  data\n}"),
        ["data"]
    );
    assert_eq!(
        found("f <- function() {\n  for (i in 1:3) total <<- i\n}"),
        ["i", "total"]
    );
    assert_eq!(found("lapply(x, function(el) out <- el)"), ["out"]);
    assert_eq!(
        found("f <- function(a, b = c(1, 2)) {\n  1\n  c <- 1\n}"),
        ["c"]
    );
    for clean in [
        // Not in a function, dotted, a formal, a member, a string, a comment.
        "f <- function(x) x\ng <- 1",
        "if (!exists(\"f\")) {\n  f <- function(x, ...) UseMethod(\"f\")\n}",
        "f <- function(x, n = 1) {\n  .val <- x\n  n <- 2\n  x$a <- 3\n}",
        "f <- function(x) {\n  \"a <- 1\" # b <- 2\n}\ng <- 1",
        "f <- function(x) {\n  g(function(el) el, x)\n}\nh <- 1",
        "f <- function() \"a\"\ng <- function() 1\nh <- 1",
    ] {
        assert_eq!(found(clean), Vec::<String>::new(), "{clean}");
    }
}

/// A generated R function assigns only dotted locals, or its own formals. No
/// Rust parameter becomes a dotted formal (a declared `r_name` can't take the
/// framework's), so a local never replaces an argument, and author R code
/// spliced into the function (`r_entry`, `r_post_checks`, a default, a vctrs
/// `ptype`) never reads one by accident (#1677). The wrappers preamble
/// (`miniextendr-api`'s registry) is left out: its helpers have fixed formals
/// and run no author code.
#[test]
fn generated_functions_assign_dotted_locals() {
    let mut texts = processed_text();
    let mut expand = |origin: &str, expansion: syn::Result<proc_macro2::TokenStream>| {
        let mut found = Vec::new();
        r_text(expansion.unwrap(), &mut found);
        assert!(!found.is_empty(), "{origin}: no R functions");
        texts.extend(found.into_iter().map(|text| (origin.to_string(), text)));
    };
    expand(
        "derive(ExternalPtr)",
        crate::externalptr_derive::derive_external_ptr(syn::parse_quote! {
            #[externalptr(r6)]
            struct Gauge {
                #[r_data]
                r: RSidecar,
                #[r_data]
                pub level: f64,
                #[r_data(read_only)]
                pub unit: String,
                #[r_data(get = "Self::span")]
                pub span: Computed,
            }
        }),
    );
    expand(
        "derive(AllEqual)",
        crate::all_equal_derive::derive_all_equal(syn::parse_quote! {
            struct Gauge {
                #[r_data]
                r: RSidecar,
                #[r_data]
                pub level: f64,
                #[r_data]
                pub unit: String,
            }
        }),
    );
    for (origin, input) in [
        (
            "derive(Vctrs), double",
            syn::parse_quote! {
                #[vctrs(class = "percent", base = "double", abbr = "%", extends = "ratio",
                    coerce = "integer", proxy_equal, proxy_compare, proxy_order, arith, math)]
                struct Percent { #[vctrs(data)] data: Vec<f64> }
            },
        ),
        (
            "derive(Vctrs), record",
            syn::parse_quote! {
                #[vctrs(class = "rational", base = "record", proxy_equal, proxy_compare,
                    proxy_order)]
                struct Rational { #[vctrs(data)] n: Vec<i32>, d: Vec<i32> }
            },
        ),
        (
            "derive(Vctrs), list",
            syn::parse_quote! {
                #[vctrs(class = "groups", base = "list", ptype = "integer()", proxy_equal,
                    proxy_compare, proxy_order)]
                struct Groups { #[vctrs(data)] data: Vec<Vec<i32>> }
            },
        ),
    ] {
        expand(origin, crate::vctrs_derive::derive_vctrs(input));
    }
    let mut found: Vec<String> = Vec::new();
    for (origin, text) in &texts {
        for name in undotted_locals(text) {
            // `.rdata_active_bindings_<Type>()` binds R6's names once, for
            // `R CMD check`: R6 sets them in the bindings it defines.
            if text.contains("self <- private <- NULL") && matches!(&*name, "self" | "private") {
                continue;
            }
            found.push(format!("{origin}: `{name}`"));
        }
    }
    found.sort();
    found.dedup();
    assert!(
        found.is_empty(),
        "generated R functions assign undotted locals; name them `.mx_*`:\n{}",
        found.join("\n")
    );
}
