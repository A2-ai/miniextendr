//! `$` / `[[` field syntax for the `#[r_data]` fields of S3, S4 and env
//! classes: `s3(r_data_accessors)`, `s4(r_data_accessors)`,
//! `env(r_data_accessors)`, their getters-only form
//! `r_data_accessors = "get"` (#1848), and their read-only form
//! `r_data_accessors = "read_only"`, whose `$<-` / `[[<-` refuse every field
//! with `miniextendr_read_only_field` (#2268).
//!
//! S3 bare pointers use one native reader for both `$` and `[[`. Other
//! receivers and writes call the helpers `#[derive(ExternalPtr)]` emits for the type
//! (`.rdata_fields_T`, `.rdata_get_T`, `.rdata_set_T`, `.rdata_no_field_T`,
//! `.rdata_read_only_T`, see
//! `externalptr_derive::generate_field_syntax_helpers`), which call the
//! per-field `.Call()` accessors. Those carry no call slot (#344, #348), so
//! each method raises a tagged condition value with its own frame as the
//! fallback (`environment()`), which `.miniextendr_frame_call` turns into the
//! generic's call: `x$keys`, `x$keys <- value` (#1851).
//!
//! No reader matches a prefix of a name (#1922). On an S3 bare pointer `$`
//! and `[[` take an exact field name, and `[[` also a whole-number position
//! in field order (`subscriptOutOfBoundsError` past the last field). An unknown name raises
//! `miniextendr_no_field` there, as a write does (#1921).
//! `s3(r_data_accessors, lookup = "list")` keeps a list's other lenience
//! (#1891): an unknown name or `NA` reads `NULL`, and `[[` takes a logical
//! or a fractional position (truncated) as a list's does. In both, a `[[`
//! index that is neither one name nor one position raises the type's
//! `field_error` classes, then `notSubsettableError`, on the user's call instead of reaching
//! `[[.default` (#1920). The S3 class also gets `names()` (the field names),
//! `as.list()` (every field, in order, `NULL` fields kept; #1890) and
//! `.DollarNames()` (#1885), and S4 and env classes `.DollarNames()`. A name
//! that is not a field falls through on a list or an environment receiver,
//! by the exact name: `$` reads a list's element with `.subset2()` (R's `$`
//! on a list matches a prefix) and an environment's through `NextMethod()`,
//! `[[` and the writes go to R's own `[[` (with `exact = TRUE`) / `$<-` /
//! `[[<-`, as do `names()` and `as.list()` there (`as.list.environment()`
//! by name on an environment, whose class attribute would send
//! `NextMethod()` to the default method, which can't coerce one). The writes
//! raise `miniextendr_no_field`, naming the R class and its fields, on a bare
//! pointer (an S3 or env object) or on an S4 object. Neither has a default
//! writer. A `[[<-` index that is not a name falls
//! through on S3 and env. S4 takes one exact name only (#1887). Under
//! `restored(refuse = "every_read")` every S3 reader first
//! checks a pointer, list or environment receiver (#1901, #1919): a restored
//! pointer and a list or environment without one are refused before the
//! index is looked at. Every replacement method puts `value` last and
//! returns the object (#1853).
//!
//! `s3(r_data_accessors, lookup = "list", list_methods)` (#2896) also gives
//! the S3 class `length()` (the number of fields, which `as.list()` has
//! too, so no value is read), `[`, `c()`, `unlist()` and `with()`, the last
//! four on `as.list(x)`: they return what the equivalent plain list does. A
//! list or environment receiver keeps R's own there too.
//!
//! The S3 `[[`, `as.list()` and `[[<-` take `...` because their generics
//! do, and read none of it on a bare pointer, so there they refuse every
//! argument in it (#2174) with `dots = empty`'s check (`dots_policy`), on
//! the generic's call, with the formal each one most likely meant and the
//! type's `field_error` classes in front: `x[["data", exatc = TRUE]]`,
//! `x[[1, 2]]`, `as.list(x, all.names = TRUE)`, `x[["data", 2]] <- v`. `[[`
//! takes `exact` as a formal after `...`, as `[[.data.frame` does, so
//! `exact = FALSE` is no extra argument; field names match exactly whatever
//! it says. A list or environment receiver hands its dots on, as before. An
//! env class's `[[` (`env_class.rs`) takes `exact` the same way and refuses
//! the rest on every receiver, since nothing reads its dots.
//!
//! A field fallback (`fallback = "Self::f"`, #2150; see
//! `miniextendr_impl::FieldFallback`) answers the names no field has
//! on the bare pointer: inside the S3 reader, or through an impl's separate
//! `.Call` on S4 and env objects (after methods on env objects). The fallback's `None` reads what an
//! unknown name reads without it. Fields win,
//! a position counts the fields only, `names()`, `as.list()` and the writes
//! don't see it, and a list or environment receiver keeps its own elements
//! for those names. With `fallback_names = "Self::g"`, `.DollarNames()`
//! offers the fallback's names after the fields (and an env class's
//! methods).
//!
//! `.DollarNames()` is registered with `@exportS3Method utils::.DollarNames`
//! (`S3method(utils::.DollarNames, Class)`): the `@method` + `@export` pair
//! writes an unqualified `S3method(.DollarNames, Class)`, which fails to load
//! with only base attached (`R CMD check` loads a namespace that way). S4
//! takes the same S3 method, which `utils` dispatches on the S4 class.

use super::{ClassSystem, FieldLookup, ParsedImpl};
use crate::naming::{RDataHelper, rdata_helper_name};

/// The names of the type's field helpers.
struct Helpers {
    fields: String,
    positions: String,
    get: String,
    list: String,
    set: String,
    no_field: String,
    /// The `miniextendr_read_only_field` refusal (#2268), which the writers
    /// of `r_data_accessors = "read_only"` call for every field.
    read_only: String,
    /// The classes in front of the methods' own errors (#1899), `NULL`
    /// without `field_error(...)`.
    error_class: String,
    /// Only referenced inside a live-check template section.
    live: String,
    /// The `.Call` entry of the impl's `fallback = "..."` (#2150), for a
    /// name no field has ([`fallback_c_entries`]).
    fallback: Option<String>,
    /// The `.Call` entry of its `fallback_names = "..."`, for
    /// `.DollarNames()`.
    fallback_names: Option<String>,
}

impl Helpers {
    fn new(parsed_impl: &ParsedImpl) -> Self {
        let type_name = parsed_impl.type_ident.to_string();
        Helpers {
            fields: rdata_helper_name(RDataHelper::Fields, &type_name),
            positions: rdata_helper_name(RDataHelper::Positions, &type_name),
            get: rdata_helper_name(RDataHelper::Get, &type_name),
            list: rdata_helper_name(RDataHelper::List, &type_name),
            set: rdata_helper_name(RDataHelper::Set, &type_name),
            no_field: rdata_helper_name(RDataHelper::NoField, &type_name),
            read_only: rdata_helper_name(RDataHelper::ReadOnly, &type_name),
            error_class: rdata_helper_name(RDataHelper::ErrorClass, &type_name),
            live: rdata_helper_name(RDataHelper::Live, &type_name),
            fallback: parsed_impl
                .field_fallback
                .as_ref()
                .map(|_| crate::naming::sidecar_fallback_c_name(&type_name)),
            fallback_names: parsed_impl
                .field_fallback
                .as_ref()
                .and_then(|fallback| fallback.names.as_ref())
                .map(|_| crate::naming::sidecar_fallback_names_c_name(&type_name)),
        }
    }

    /// The fallback's read of `name`, a name no field has, on the bare
    /// pointer `receiver` (#2150): the method returns the value the fallback
    /// has for it. The method passes its own frame (`environment()`) as the
    /// value of `None`, which the entry hands back untouched, so no value the
    /// fallback computes can be taken for it; the lines after these decide
    /// what `None` reads. Nothing without a fallback.
    fn fallback_read(&self, receiver: &str, name: &str, indent: &str) -> Vec<String> {
        let Some(entry) = &self.fallback else {
            return Vec::new();
        };
        let mut lines = vec![format!(
            "{indent}.val <- .Call({entry}, {receiver}, {name}, environment())"
        )];
        lines.extend(guard(indent));
        lines.push(format!(
            "{indent}if (!identical(.val, environment())) return(.val)"
        ));
        lines
    }

    /// The last lines of a `$<-` / `[[<-` once `name` is known to be a
    /// field: under `r_data_accessors` the write through `.rdata_set_<Type>`
    /// on `receiver`, checked, and the object `x`; under `r_data_accessors =
    /// "read_only"` the `miniextendr_read_only_field` refusal (#2268), on
    /// the method's call, naming the R class of `x`.
    fn field_write(&self, parsed_impl: &ParsedImpl, receiver: &str, name: &str) -> Vec<String> {
        if !parsed_impl.r_data_accessors.setters() {
            return vec![format!("  {}({name}, x, environment())", self.read_only)];
        }
        let mut lines = vec![format!("  .val <- {}({receiver}, {name}, value)", self.set)];
        lines.extend(guard("  "));
        lines.push("  x".to_string());
        lines
    }

    /// The call of the impl's `fallback_names` entry (#2150) on the bare
    /// pointer `receiver`, for `.DollarNames()`; `None` without one. The
    /// entry gives `character(0)` for a pointer without its Rust value, so
    /// completion still never raises on a restored object.
    fn fallback_names_call(&self, receiver: &str) -> Option<String> {
        let entry = self.fallback_names.as_ref()?;
        Some(format!(".Call({entry}, {receiver})"))
    }

    /// The last lines of a `.DollarNames()` with a `fallback_names` (#2150):
    /// `value`, which reads the fallback's names (or a list's own), bound to
    /// `.val` and checked, then `pattern` over `known` and `.val`, each name
    /// once (a name the fallback shares with a field reads the field).
    fn dollar_names_with_fallback(value: &str, known: &str) -> Vec<String> {
        let mut lines = vec![format!("  .val <- {value}")];
        lines.extend(guard("  "));
        lines.push(format!(
            "  grep(pattern, unique(c({known}, .val)), value = TRUE)"
        ));
        lines
    }

    /// Under `restored(refuse = "every_read")` (#1901), the check a read
    /// that reaches no accessor makes first on the bare pointer `receiver`:
    /// a pointer without its Rust value raises the type's restored error. A
    /// type without the option emits none of these lines.
    fn live_check(&self, receiver: &str, indent: &str) -> Vec<String> {
        let mut lines = vec![
            ".__MX_IF_LIVE__".to_string(),
            format!("{indent}.val <- {}({receiver}, TRUE)", self.live),
        ];
        lines.extend(guard(indent));
        lines.push(".__MX_END__".to_string());
        lines
    }

    /// The first check of every S3 reader under `restored(refuse =
    /// "every_read")` (#1901, #1919), on a bare pointer and on a list or
    /// environment receiver: a pointer without its Rust value, a `.ptr` that
    /// is one, and a list or environment that carries none (the shape an
    /// earlier release may have saved) raise the type's refusal before the
    /// index is looked at, so a position or an unknown name is refused too.
    /// An atomic receiver was never saved; its field reads refuse it.
    /// `receiver` is the object in the method's frame (`x`, `with()`'s
    /// `data`, `c()`'s `..1`).
    fn every_read_check(&self, receiver: &str, delegated: Option<&str>) -> Vec<String> {
        // On a bare pointer a getter can do this check itself, but only
        // when no other diagnostic or user code can run before that getter.
        let skip = delegated.map_or_else(String::new, |test| {
            format!(" &&\n      !(typeof({receiver}) == \"externalptr\" && {test})")
        });
        let mut lines = vec![
            ".__MX_IF_LIVE__".to_string(),
            format!(
                "  if (typeof({receiver}) %in% c(\"externalptr\", \"list\", \"environment\"){skip}) {{",
            ),
        ];
        lines.push(format!("    .val <- {}({receiver}, TRUE)", self.live));
        lines.extend(guard("    "));
        lines.push("  }".to_string());
        lines.push(".__MX_END__".to_string());
        lines
    }

    /// The guard of the S3 `.DollarNames()`, which reads a list's or
    /// environment's own `names()`: under `restored(refuse = "every_read")`
    /// a receiver without a live Rust value (#1901), a restored pointer or a
    /// list or environment carrying one or none (#1919), completes to the
    /// field names, which need no value (#2218), since its `names()` would
    /// refuse. A serde type's restored pointer gets its value back in the
    /// check first (#2186). `.DollarNames()` serves completion, so it never
    /// raises. The S4 and env completions read only static names and the
    /// fallback's, whose entry gives none without a value, so they need no
    /// guard.
    fn dollar_names_guard(&self) -> String {
        format!(
            ".__MX_IF_LIVE__\n  if (!{live}(x, FALSE)) return(grep(pattern, {fields}, value = TRUE))\n.__MX_END__",
            live = self.live,
            fields = self.fields,
        )
    }
}

/// The tagged-condition guard after an accessor call: the method's frame is
/// the raise fallback, resolved to the generic's call (#1851).
fn guard(indent: &str) -> Vec<String> {
    crate::method_return_builder::condition_check_lines_with_default(indent, "environment()")
}

/// The formals of the S3 `[[` reader: `exact` after `...`, as
/// `[[.data.frame` has it, so R matches it by name and `...` holds only
/// what the reader refuses (#2174).
const SUBSET_FORMALS: &str = "x, i, ..., exact = TRUE";

/// The formals of the S3 `[` of `list_methods` (#2896).
const LIST_SUBSET_FORMALS: &str = "x, i, ...";

/// The formals of the S3 `as.list()` reader, its generic's.
const AS_LIST_FORMALS: &str = "x, ...";

/// The formals of the S3 `[[<-` writer, `value` last (#1853).
const SUBSET_ASSIGN_FORMALS: &str = "x, i, ..., value";

/// The formals of an env class's `[[`: its `$`'s, then `...` and `exact`,
/// as the S3 `[[` has them (#2174).
pub(super) const ENV_SUBSET_FORMALS: &str = "self, name, ..., exact = TRUE";

/// The check a method with `formals` makes before it reads its index
/// (#2174): `dots = empty`'s statement
/// ([`DotsPolicy::r_check`](crate::dots_policy::DotsPolicy::r_check)), which
/// refuses every argument in `...` on the generic's call (the method's
/// frame), with the formal each one most likely meant. `class` is an R
/// expression for the classes in front, the type's `field_error` classes.
fn dots_check(formals: &str, class: Option<&str>, indent: &str) -> String {
    let check = crate::dots_policy::DotsPolicy::empty(class.map(str::to_owned))
        .r_check(formals, Some("environment()"))
        .expect("the methods take `...`");
    format!("{indent}{check}")
}

/// The first line of an env class's `[[` (#2174): it takes no argument
/// past `name` but `exact`, which it ignores (field and method names match
/// exactly), and nothing reads its `...`, on any receiver. Under
/// `env(r_data_accessors)` the refusal carries the type's `field_error`
/// classes.
pub(super) fn env_subset_dots_check(parsed_impl: &ParsedImpl) -> String {
    let class = parsed_impl
        .r_data_accessors
        .enabled()
        .then(|| Helpers::new(parsed_impl).error_class);
    dots_check(ENV_SUBSET_FORMALS, class.as_deref(), "  ")
}

/// The help topic of the field methods (and of the S3 and vctrs class
/// environment):
/// the impl block's own `@rdname`, else the class page (#1900).
pub(super) fn topic(parsed_impl: &ParsedImpl) -> String {
    crate::roxygen::rdname_value(&parsed_impl.doc_tags)
        .map_or_else(|| parsed_impl.class_name(), str::to_owned)
}

/// The page lines of a field method's block: `@rdname` its topic
/// ([`topic`]) with the `@param` lines of `params` the page needs, or, on a
/// topic the author names with the impl's `@rdname`, `@order NaN` and no
/// `@param` lines: the topic's own block documents the arguments, and a
/// later block's `@param` would replace its text (#1590).
pub(super) fn page_lines(parsed_impl: &ParsedImpl, params: &[(&str, &str)]) -> Vec<String> {
    let topic = topic(parsed_impl);
    let mut lines = vec![format!("#' @rdname {topic}")];
    if topic == parsed_impl.class_name() {
        lines.extend(param_lines(parsed_impl, params));
    } else {
        lines.push(format!("#' {}", crate::roxygen::ORDER_AFTER_TOPIC_BLOCKS));
    }
    lines
}

/// The `@param value` text of the writers: the new value, or under
/// `r_data_accessors = "read_only"` the refused one (#2268).
fn value_param(parsed_impl: &ParsedImpl) -> &'static str {
    if parsed_impl.list_methods && parsed_impl.r_data_accessors.setters() {
        "The new field value. For `[<-`, a list with one value per selected field, in order. All replacements are checked before any field changes."
    } else if parsed_impl.r_data_accessors.setters() {
        "The new value of the field."
    } else {
        "A value for a field; the fields are read-only, so the assignment is refused."
    }
}

/// The test of a `[[` / `[[<-` index (or env's `$` / `[[` name): a field
/// name is a length-1 character vector naming a field.
fn not_a_field_name(var: &str, fields: &str) -> String {
    format!("!is.character({var}) || length({var}) != 1L || is.na(match({var}, {fields}))")
}

/// A top-level check, emitted next to the class's methods, that the type has
/// the field helpers: an impl that opts in for a type without an `RSidecar`
/// selector or without a `pub` `#[r_data]` field fails at install time
/// instead of at the first `$` (for env, at every method call).
fn load_check(parsed_impl: &ParsedImpl, system: &str) -> String {
    let helpers = Helpers::new(parsed_impl);
    let type_name = parsed_impl.type_ident.to_string();
    format!(
        "if (!is.character(get0(\"{fields}\", envir = topenv(environment()), inherits = FALSE))) \
         stop(\"`{system}(r_data_accessors)` on `{type_name}` needs the field helpers \
         `#[derive(ExternalPtr)]` emits for a type with an `#[r_data]` `RSidecar` selector and a \
         `pub` `#[r_data]` field\", call. = FALSE)",
        fields = helpers.fields,
    )
}

/// The `@param` lines of the field methods on the class page, without the
/// names the constructor documents there: roxygen2 keeps the last `@param`
/// of a name on a page, and these blocks must not replace the constructor's
/// text. An env class's `Class$new()` lists its arguments in a `\describe{}`
/// list, not as `@param` lines, so it takes nothing away. (The type's
/// standalone accessors, which documented `x` / `value` on the page named
/// after the type, are internal under field syntax, #1900.)
fn param_lines(parsed_impl: &ParsedImpl, params: &[(&str, &str)]) -> Vec<String> {
    let documented: Vec<String> = parsed_impl
        .constructor()
        .filter(|_| parsed_impl.class_system != ClassSystem::Env)
        .map(|ctor| {
            let formals = ctor.formals();
            crate::r_wrapper_builder::r_formal_names(&ctor.sig.inputs, &formals)
                .map(|(name, _)| name)
                .collect()
        })
        .unwrap_or_default();
    params
        .iter()
        .filter(|(name, _)| !documented.iter().any(|f| f == name))
        .map(|(name, text)| format!("#' @param {name} {text}"))
        .collect()
}

/// The roxygen block of an S3 or env field method `<generic>.<Class>`: on the
/// class's topic ([`page_lines`]) for an exported class with a page, else no
/// page. The method is registered (`S3method()`) when `register` is set.
fn s3_method_doc(
    lines: &mut Vec<String>,
    parsed_impl: &ParsedImpl,
    generic: &str,
    on_page: bool,
    register: bool,
    params: &[(&str, &str)],
) {
    let class_name = parsed_impl.class_name();
    if on_page {
        lines.extend(page_lines(parsed_impl, params));
    } else {
        lines.push("#' @noRd".to_string());
    }
    lines.push(format!("#' @method {generic} {class_name}"));
    if register {
        lines.push("#' @export".to_string());
    }
}

/// The roxygen block of a `.DollarNames.<Class>` method: on the class's
/// topic ([`page_lines`]) for an exported class with a page, else no page,
/// and registered with `@exportS3Method utils::.DollarNames` when `register`
/// is set (see the module docs for why not `@method` + `@export`).
fn dollar_names_doc(
    lines: &mut Vec<String>,
    parsed_impl: &ParsedImpl,
    on_page: bool,
    register: bool,
) {
    if on_page {
        lines.extend(page_lines(
            parsed_impl,
            &[
                ("x", "An object."),
                (
                    "pattern",
                    "A regular expression; the names matching it are the completions.",
                ),
            ],
        ));
    } else {
        lines.push("#' @noRd".to_string());
    }
    if register {
        lines.push("#' @exportS3Method utils::.DollarNames".to_string());
    }
}

/// `$.Class`, `[[.Class`, `names.Class`, `as.list.Class` and
/// `.DollarNames.Class`, and with writers `$<-.Class` / `[[<-.Class` (which
/// refuse every field under `r_data_accessors = "read_only"`, #2268), for an
/// S3 class with `s3(r_data_accessors)`; under `list_methods` (#2896) also
/// `length.Class`, `[.Class`, `c.Class`, `unlist.Class` and `with.Class`.
///
/// The receiver is the classed pointer the constructor (or the package's own
/// R code) returns, on which the reads look the fields up as a list's do, or
/// a list or environment carrying the pointer in `.ptr` (#1469), whose own
/// elements a name that is not a field reaches through `NextMethod()`.
pub(super) fn s3_field_methods(
    parsed_impl: &ParsedImpl,
    on_page: bool,
    register: bool,
) -> Vec<String> {
    let class_name = parsed_impl.class_name();
    let h = Helpers::new(parsed_impl);
    let def = |generic: &str| crate::naming::r_def_name(&format!("{generic}.{class_name}"));
    let mut lines = vec![
        format!(
            "# Field syntax for the `#[r_data]` fields of {} (`s3(r_data_accessors)`).",
            parsed_impl.type_ident
        ),
        load_check(parsed_impl, "s3"),
        String::new(),
    ];

    let class_lit = format!("\"{}\"", crate::naming::r_string_escape(&class_name));
    let x = ("x", "An object.");
    // One text for `[[`, `as.list()` and `[[<-`, which share the page.
    let dots = (
        "...",
        if parsed_impl.list_methods {
            "For `c()`, the objects to combine; `with()` ignores it. Otherwise passed on by a \
             list or an environment carrying the pointer; on the pointer itself any argument \
             here is refused."
        } else {
            "Passed on by a list or an environment carrying the pointer; on the pointer \
             itself any argument here is refused."
        },
    );
    let exact = (
        "exact",
        "Ignored on the pointer itself, whose field names match exactly. A list or an \
         environment carrying the pointer reads its own elements with `exact = TRUE` \
         whatever is passed.",
    );
    // One text per name for the page: roxygen2 keeps the last `@param` of a
    // name on a page, so the reader's and the writer's blocks say the same.
    let fallback = h.fallback.is_some();
    let (name, i) = match parsed_impl.field_lookup {
        FieldLookup::Strict if fallback => (
            (
                "name",
                "A field name, exactly; on the pointer itself another name is read through \
                 the class's fallback, an error when it has no value for it.",
            ),
            (
                "i",
                "A field name, exactly; `[[` on the pointer itself also takes a whole-number \
                 position in the field order and reads another name through the class's \
                 fallback. On a list or an environment carrying the pointer, any other index \
                 goes to the object's own `[[` / `[[<-`, which matches names exactly.",
            ),
        ),
        FieldLookup::List if fallback => (
            (
                "name",
                "A field name, exactly; on the pointer itself another name is read through \
                 the class's fallback, `NULL` when it has no value for it.",
            ),
            (
                "i",
                "A field name, exactly; `[[` on the pointer itself also takes a position in \
                 the field order, as for a list, and reads another name through the class's \
                 fallback. On a list or an environment carrying the pointer, any other index \
                 goes to the object's own `[[` / `[[<-`, which matches names exactly.",
            ),
        ),
        FieldLookup::Strict => (
            (
                "name",
                "A field name, exactly; on the pointer itself any other name is an error.",
            ),
            (
                "i",
                "A field name, exactly; `[[` on the pointer itself also takes a whole-number \
                 position in the field order. On a list or an environment carrying the \
                 pointer, any other index goes to the object's own `[[` / `[[<-`, which \
                 matches names exactly.",
            ),
        ),
        FieldLookup::List => (
            (
                "name",
                "A field name, exactly; on the pointer itself any other name reads `NULL`.",
            ),
            (
                "i",
                "A field name, exactly; `[[` on the pointer itself also takes a position in \
                 the field order, as for a list. On a list or an environment carrying the \
                 pointer, any other index goes to the object's own `[[` / `[[<-`, which \
                 matches names exactly.",
            ),
        ),
    };
    // `[` shares the page and takes any index a list does.
    let list_index = format!(
        "{} `[` takes any index a list does and returns a plain list.",
        i.1
    );
    let i = if parsed_impl.list_methods {
        ("i", list_index.as_str())
    } else {
        i
    };
    let value = ("value", value_param(parsed_impl));

    // `$`: an exact field name reads the field. On a bare pointer any other
    // name raises `miniextendr_no_field`, or reads NULL under
    // `lookup = "list"`; a list receiver reads its own element by the exact
    // name (`.subset2()`: R's `$` on a list would match a prefix, #1922), an
    // environment receiver through R's `$`, which is exact there.
    s3_method_doc(&mut lines, parsed_impl, "$", on_page, register, &[x, name]);
    lines.push(format!("{} <- function(x, name) {{", def("$")));
    let read =
        crate::naming::sidecar_read_c_name(&crate::naming::ident_name(&parsed_impl.type_ident));
    let list = if parsed_impl.field_lookup == FieldLookup::List {
        "TRUE"
    } else {
        "FALSE"
    };
    let pointer_read = |index: &str| {
        let entry = format!(
            "    .val <- .Call({read}, x, environment(), quote({index}), {class_lit}, {list})"
        );
        let result = "    return(if (inherits(.val, \"rust_condition_value\")) .miniextendr_field_value(.val, environment()) else .val)";
        [entry, result.to_string(), "  }".to_string()]
    };
    lines.push("  if (typeof(x) == \"externalptr\") {".to_string());
    lines.extend(pointer_read("name"));
    lines.extend(h.every_read_check("x", None));
    lines.push(format!("  if (is.na(match(name, {}))) {{", h.fields));
    lines.push("    if (is.list(x)) return(.subset2(x, name))".to_string());
    lines.push("    return(NextMethod())".to_string());
    lines.push("  }".to_string());
    lines.push(format!("  .val <- {}(x, name)", h.get));
    lines.push(crate::method_return_builder::plain_return(
        "  ",
        "environment()",
    ));
    lines.push("}".to_string());
    lines.push(String::new());

    // `[[`: on a bare pointer one exact name or one position. The default
    // takes a whole number only and refuses an unknown name with
    // `miniextendr_no_field`; `lookup = "list"` takes a number or a logical
    // as a list's `[[` does, and reads NULL for NA or an unknown name.
    // Other indices raise the bad-index error (#1920). The bare pointer first
    // refuses any argument in `...` (#2174); `exact` is a formal, ignored
    // there. A list or environment receiver reaches its own `[[` for
    // everything but an exact field, with its dots and `exact = TRUE`
    // whatever the call passed (#1922).
    s3_method_doc(
        &mut lines,
        parsed_impl,
        "[[",
        on_page,
        register,
        &[x, i, dots, exact],
    );
    lines.push(format!("{} <- function({SUBSET_FORMALS}) {{", def("[[")));
    lines.push("  if (typeof(x) == \"externalptr\") {".to_string());
    // On a refused call only, check liveness before the unused-dots error.
    lines.push("    if (...length()) {".to_string());
    lines.extend(h.live_check("x", "      "));
    let check = crate::dots_policy::DotsPolicy::empty(Some(h.error_class.clone()))
        .r_check_nonempty(SUBSET_FORMALS, Some("environment()"))
        .expect("the method takes `...`");
    lines.push(format!("      {check}"));
    lines.push("    }".to_string());
    // Only classed indexes need R's length/is.numeric/trunc dispatch.
    lines.extend(pointer_read(&format!(
        "if (is.object(i)) .miniextendr_field_object(i, {}, {class_lit}, {list}, environment(), {}) else i",
        h.fields, h.error_class,
    )));
    lines.extend(h.every_read_check("x", None));
    lines.push(format!("  if ({}) {{", not_a_field_name("i", &h.fields)));
    lines.push("    return(NextMethod(exact = TRUE))".to_string());
    lines.push("  }".to_string());
    lines.push(format!("  .val <- {}(x, i)", h.get));
    lines.push(crate::method_return_builder::plain_return(
        "  ",
        "environment()",
    ));
    lines.push("}".to_string());
    lines.push(String::new());

    // `names()` and `as.list()` on a bare pointer only (#1890): a list or
    // environment receiver keeps R's own, so `names(x)` agrees with
    // `length(x)` and `x[[i]]` there. An environment gets
    // `as.list.environment()` by name: its class attribute would send
    // `NextMethod()` to `as.list.default()`, which can't coerce one.
    // The native projection preserves NULLs and public field order. A pointer
    // accepts no arguments in `...`, unlike an environment.
    // (#2174); an environment's `as.list()` takes `all.names` / `sorted`.
    s3_method_doc(&mut lines, parsed_impl, "names", on_page, register, &[x]);
    lines.push(format!("{} <- function(x) {{", def("names")));
    lines.extend(h.every_read_check("x", None));
    lines.push("  if (typeof(x) != \"externalptr\") return(NextMethod())".to_string());
    lines.push(format!("  {}", h.fields));
    lines.push("}".to_string());
    lines.push(String::new());

    s3_method_doc(
        &mut lines,
        parsed_impl,
        "as.list",
        on_page,
        register,
        &[x, dots],
    );
    lines.push(format!(
        "{} <- function({AS_LIST_FORMALS}) {{",
        def("as.list")
    ));
    lines.extend(h.every_read_check("x", Some("!...length()")));
    lines.push("  if (is.environment(x)) return(as.list.environment(x, ...))".to_string());
    lines.push("  if (typeof(x) != \"externalptr\") return(NextMethod())".to_string());
    lines.push(dots_check(AS_LIST_FORMALS, Some(&h.error_class), "  "));
    lines.push(format!("  .val <- {}(x)", h.list));
    lines.extend(guard("  "));
    lines.push(format!("  names(.val) <- {}", h.fields));
    lines.push("  .val".to_string());
    lines.push("}".to_string());
    lines.push(String::new());

    // `.DollarNames()` (#1885): the fields, then a list's or environment's
    // own names. It reads only names, so it never raises; under
    // `restored(refuse = "every_read")` a restored pointer completes to the
    // fields alone (#1901, #2218).
    dollar_names_doc(&mut lines, parsed_impl, on_page, register);
    lines.push(format!(
        "{} <- function(x, pattern = \"\") {{",
        def(".DollarNames")
    ));
    lines.push(h.dollar_names_guard());
    match h.fallback_names_call("x") {
        // The fallback's names follow the fields on the bare pointer, where
        // `$` reads them (#2150).
        Some(call) => lines.extend(Helpers::dollar_names_with_fallback(
            &format!("if (typeof(x) == \"externalptr\") {call} else names(x)"),
            &h.fields,
        )),
        None => lines.push(format!(
            "  grep(pattern, c({}, if (typeof(x) != \"externalptr\") names(x)), value = TRUE)",
            h.fields
        )),
    }
    lines.push("}".to_string());
    lines.push(String::new());

    // `list_methods` (#2896): the rest of what a list answers, each method
    // on `as.list(x)`. `length()` counts the names, which are `as.list()`'s,
    // and reads no value. A list or environment receiver keeps R's own.
    if parsed_impl.list_methods {
        let recursive = (
            "recursive",
            "Whether to flatten nested lists too, as for a list. A pointer among the values \
             stays one element.",
        );
        let use_names = ("use.names", "Whether to keep the names, as for a list.");

        s3_method_doc(&mut lines, parsed_impl, "length", on_page, register, &[x]);
        lines.push(format!("{} <- function(x) {{", def("length")));
        lines.extend(h.every_read_check("x", None));
        lines.push("  if (typeof(x) != \"externalptr\") return(NextMethod())".to_string());
        lines.push(format!("  length({})", h.fields));
        lines.push("}".to_string());
        lines.push(String::new());

        s3_method_doc(
            &mut lines,
            parsed_impl,
            "[",
            on_page,
            register,
            &[x, i, dots],
        );
        lines.push(format!(
            "{} <- function({LIST_SUBSET_FORMALS}) {{",
            def("[")
        ));
        lines.extend(h.every_read_check("x", None));
        lines.push("  if (typeof(x) != \"externalptr\") return(NextMethod())".to_string());
        lines.push(dots_check(LIST_SUBSET_FORMALS, Some(&h.error_class), "  "));
        if parsed_impl.selective {
            // Subset a named vector of positions with R's own rules. Passing
            // those positions on avoids forcing a subscript expression twice.
            lines.push("  if (missing(i)) return(as.list(x))".to_string());
            lines.push(format!("  .wanted <- {}[i]", h.positions));
            lines
                .push("  .selected <- sort.int(unique(unname(.wanted)), na.last = NA)".to_string());
            lines.push(format!("  .val <- {}(x, .selected)", h.list));
            lines.extend(guard("  "));
            lines.push("  .result <- .val[match(.wanted, .selected)]".to_string());
            lines.push("  names(.result) <- names(.wanted)".to_string());
            lines.push("  .result".to_string());
        } else {
            lines.push("  if (missing(i)) as.list(x) else as.list(x)[i]".to_string());
        }
        lines.push("}".to_string());
        lines.push(String::new());

        // `c()` dispatches on its first argument, `..1`. A later pointer
        // goes through its own `c()`: the plain list of a class with these
        // methods, and for any other pointer the one-element list `c()`
        // makes of it anyway. `quote = TRUE` keeps `do.call()` from
        // evaluating a language object among the values.
        s3_method_doc(
            &mut lines,
            parsed_impl,
            "c",
            on_page,
            register,
            &[dots, recursive, use_names],
        );
        lines.push(format!(
            "{} <- function(..., recursive = FALSE, use.names = TRUE) {{",
            def("c")
        ));
        lines.extend(h.every_read_check("..1", None));
        lines.push("  if (typeof(..1) != \"externalptr\") return(NextMethod())".to_string());
        lines.push("  .args <- list(...)".to_string());
        lines.push("  .args[[1L]] <- as.list(..1)".to_string());
        lines.push(
            "  .args[-1L] <- lapply(.args[-1L], function(.arg) if (typeof(.arg) == \"externalptr\") c(.arg) else .arg)"
                .to_string(),
        );
        lines.push(
            "  do.call(\"c\", c(.args, list(recursive = recursive, use.names = use.names)), quote = TRUE)"
                .to_string(),
        );
        lines.push("}".to_string());
        lines.push(String::new());

        s3_method_doc(
            &mut lines,
            parsed_impl,
            "unlist",
            on_page,
            register,
            &[x, recursive, use_names],
        );
        lines.push(format!(
            "{} <- function(x, recursive = TRUE, use.names = TRUE) {{",
            def("unlist")
        ));
        lines.extend(h.every_read_check("x", None));
        lines.push("  if (typeof(x) != \"externalptr\") return(NextMethod())".to_string());
        lines
            .push("  unlist(as.list(x), recursive = recursive, use.names = use.names)".to_string());
        lines.push("}".to_string());
        lines.push(String::new());

        // `with.default()`'s body for every receiver: through `NextMethod()`
        // its `substitute(expr)` would give the symbol `expr`.
        s3_method_doc(
            &mut lines,
            parsed_impl,
            "with",
            on_page,
            register,
            &[
                ("data", "An object."),
                (
                    "expr",
                    "An expression, evaluated with the fields as variables and then in the \
                     caller's environment.",
                ),
                dots,
            ],
        );
        lines.push(format!("{} <- function(data, expr, ...) {{", def("with")));
        lines.extend(h.every_read_check("data", None));
        lines.push(
            "  eval(substitute(expr), if (typeof(data) == \"externalptr\") as.list(data) else data, enclos = parent.frame())"
                .to_string(),
        );
        lines.push("}".to_string());
        lines.push(String::new());
    }

    if !parsed_impl.r_data_accessors.writers() {
        return lines;
    }

    if parsed_impl.list_methods && parsed_impl.r_data_accessors.setters() {
        let assign = crate::naming::sidecar_assign_c_name(&crate::naming::ident_name(
            &parsed_impl.type_ident,
        ));
        s3_method_doc(
            &mut lines,
            parsed_impl,
            "[<-",
            on_page,
            register,
            &[x, i, dots, value],
        );
        lines.push(format!("{} <- function(x, i, ..., value) {{", def("[<-")));
        lines.push("  if (typeof(x) != \"externalptr\") return(NextMethod())".to_string());
        lines.push(dots_check("x, i, ..., value", Some(&h.error_class), "  "));
        lines.push(format!("  .positions <- {}", h.positions));
        lines.push("  if (!missing(i)) {".to_string());
        lines.push("    .positions <- .positions[i]".to_string());
        // R's subsetting turns unknown names into NA. Retain the requested
        // names for the field-assignment condition, not for successful reads.
        lines.push("    if (is.character(i)) names(.positions) <- i".to_string());
        lines.push("  }".to_string());
        lines.push(format!("  .val <- .Call({assign}, x, .positions, value)"));
        lines.push("  if (inherits(.val, \"rust_condition_value\")) .miniextendr_field_value(.val, environment())".to_string());
        lines.push("  x".to_string());
        lines.push("}".to_string());
        lines.push(String::new());
    }

    // The writers: a field is written, or under `r_data_accessors =
    // "read_only"` refused (#2268); any other name is refused on the bare
    // pointer and goes to a list's or environment's own `$<-` / `[[<-`.
    s3_method_doc(
        &mut lines,
        parsed_impl,
        "$<-",
        on_page,
        register,
        &[x, name, value],
    );
    lines.push(format!("{} <- function(x, name, value) {{", def("$<-")));
    lines.push(format!("  if (is.na(match(name, {}))) {{", h.fields));
    lines.push(format!(
        "    if (typeof(x) == \"externalptr\") {}(name, environment(), {class_lit})",
        h.no_field
    ));
    lines.push("    return(NextMethod())".to_string());
    lines.push("  }".to_string());
    lines.extend(h.field_write(parsed_impl, "x", "name"));
    lines.push("}".to_string());
    lines.push(String::new());

    s3_method_doc(
        &mut lines,
        parsed_impl,
        "[[<-",
        on_page,
        register,
        &[x, i, dots, value],
    );
    // The bare pointer refuses any argument in `...` (#2174): `x[["a", 2]] <-
    // v` would otherwise write `a`. A list or environment receiver hands
    // them to its own `[[<-`.
    lines.push(format!(
        "{} <- function({SUBSET_ASSIGN_FORMALS}) {{",
        def("[[<-")
    ));
    lines.push("  if (typeof(x) == \"externalptr\") {".to_string());
    lines.push(dots_check(
        SUBSET_ASSIGN_FORMALS,
        Some(&h.error_class),
        "    ",
    ));
    lines.push("  }".to_string());
    lines.push(format!("  if ({}) {{", not_a_field_name("i", &h.fields)));
    lines.push(format!(
        "    if (typeof(x) == \"externalptr\" && is.character(i) && length(i) == 1L) {}(i, environment(), {class_lit})",
        h.no_field
    ));
    lines.push("    return(NextMethod())".to_string());
    lines.push("  }".to_string());
    lines.extend(h.field_write(parsed_impl, "x", "i"));
    lines.push("}".to_string());
    lines.push(String::new());
    lines
}

/// Check an S4 `[[` / `[[<-` index (#1887). Match the primitive's formals:
/// omitting `j` silently drops a second index, and adding `exact` introduces
/// a `.local` frame which would hide the user's call. Count an explicit
/// empty `j` too (`x[[i, ]]`). Only the reader accepts a named `exact`.
/// Neither method evaluates the extra arguments.
fn s4_subset_guards(h: &Helpers, class_lit: &str, write: bool) -> Vec<String> {
    let (arity, candidates) = if write {
        (3, r#"c("x", "i", "value")"#)
    } else {
        // A second `exact` is an error. Don't suggest its own name.
        (2, r#"base::setdiff(c("x", "i", "exact"), .extra)"#)
    };
    let mut lines = vec![
        format!("  if (...length() || !missing(j) || nargs() > {arity}L) {{"),
        "    .extra <- ...names()".to_string(),
        "    if (is.null(.extra)) .extra <- character(...length())".to_string(),
        format!(
            "    if (!missing(j) || nargs() > {arity}L + ...length()) \
             .extra <- c(if (\"j\" %in% names(sys.call())) \"j\" else \"\", .extra)"
        ),
    ];
    if !write {
        lines.push(
            "    if (\"exact\" %in% .extra) .extra <- .extra[-match(\"exact\", .extra)]"
                .to_string(),
        );
    }
    lines.push(format!(
        "    .miniextendr_check_dots(.extra, length(.extra), {candidates}, class = {}, call = environment())",
        h.error_class
    ));
    lines.push("  }".to_string());
    lines.push(format!(
        "  if (missing(i) || !is.character(i) || length(i) != 1L || is.na(i)) \
         stop(base::errorCondition(sprintf(\"Expected one field name for `%s`\", {class_lit}), \
         class = c({}, \"miniextendr_no_field\"), call = .miniextendr_frame_call(environment())))",
        h.error_class
    ));
    lines
}

/// `$`, `[[`, `.DollarNames.Class`, and with writers
/// `$<-` and `[[<-` (refusing every field under `r_data_accessors =
/// "read_only"`, #2268), for an S4 class with `s4(r_data_accessors)`. An S4
/// object of the class is no list (its only slot is `ptr`), so a name that
/// is not a field raises `miniextendr_no_field`. The methods pass `x@ptr` to
/// the accessors. `.DollarNames` is an S3 method, which `utils` dispatches on
/// the S4 class; it is registered unless the class is `noexport`, as an S3
/// class's methods are.
pub(super) fn s4_field_methods(
    parsed_impl: &ParsedImpl,
    on_page: bool,
    export: bool,
) -> Vec<String> {
    let class_name = parsed_impl.class_name();
    let class_lit = format!("\"{}\"", crate::naming::r_string_escape(&class_name));
    let h = Helpers::new(parsed_impl);
    let mut lines = vec![
        format!(
            "# Field syntax for the `#[r_data]` fields of {} (`s4(r_data_accessors)`).",
            parsed_impl.type_ident
        ),
        load_check(parsed_impl, "s4"),
        String::new(),
    ];
    let doc = |lines: &mut Vec<String>, generic: &str, params: &[(&str, &str)]| {
        if on_page {
            lines.extend(page_lines(parsed_impl, params));
        } else {
            lines.push("#' @noRd".to_string());
        }
        if export {
            lines.push(format!("#' @exportMethod {generic}"));
        }
    };
    let x = ("x", "An object.");
    let name = (
        "name",
        if h.fallback.is_some() {
            "A field name, or a name the class's fallback reads."
        } else {
            "A field name."
        },
    );
    let value = ("value", value_param(parsed_impl));

    let i = ("i", name.1);
    let j = ("j", "Unused. Supply exactly one field name.");
    let dots = (
        "...",
        "Only `exact` is accepted on reads. Names always match exactly.",
    );

    for (generic, index, formals, params) in [
        ("$", "name", "x, name", &[x, name][..]),
        ("[[", "i", "x, i, j, ...", &[x, i, j, dots][..]),
    ] {
        doc(&mut lines, generic, params);
        lines.push(format!(
            "methods::setMethod(\"{generic}\", {class_lit}, function({formals}) {{"
        ));
        if generic == "[[" {
            // Refuse a restored pointer before checking even an invalid index.
            lines.extend(h.live_check("x@ptr", "  "));
            lines.extend(s4_subset_guards(&h, &class_lit, false));
        }
        lines.push(format!("  if (is.na(match({index}, {}))) {{", h.fields));
        if generic == "$" {
            lines.extend(h.live_check("x@ptr", "    "));
        }
        lines.extend(h.fallback_read("x@ptr", index, "    "));
        lines.push(format!(
            "    {}({index}, environment(), {class_lit})",
            h.no_field
        ));
        lines.push("  }".to_string());
        lines.push(format!("  .val <- {}(x@ptr, {index})", h.get));
        lines.push(crate::method_return_builder::plain_return(
            "  ",
            "environment()",
        ));
        lines.push("})".to_string());
        lines.push(String::new());
    }

    dollar_names_doc(&mut lines, parsed_impl, on_page, !parsed_impl.noexport);
    lines.push(format!(
        "{} <- function(x, pattern = \"\") {{",
        crate::naming::r_def_name(&format!(".DollarNames.{class_name}"))
    ));
    match h.fallback_names_call("x@ptr") {
        Some(call) => lines.extend(Helpers::dollar_names_with_fallback(&call, &h.fields)),
        None => lines.push(format!("  grep(pattern, {}, value = TRUE)", h.fields)),
    }
    lines.push("}".to_string());
    lines.push(String::new());

    if parsed_impl.r_data_accessors.writers() {
        for (generic, index, formals, params) in [
            ("$<-", "name", "x, name, value", &[x, name, value][..]),
            (
                "[[<-",
                "i",
                "x, i, j, ..., value",
                &[x, i, j, dots, value][..],
            ),
        ] {
            doc(&mut lines, generic, params);
            lines.push(format!(
                "methods::setMethod(\"{generic}\", {class_lit}, function({formals}) {{"
            ));
            if generic == "[[<-" {
                lines.extend(s4_subset_guards(&h, &class_lit, true));
            }
            lines.push(format!(
                "  if (is.na(match({index}, {}))) {}({index}, environment(), {class_lit})",
                h.fields, h.no_field
            ));
            lines.extend(h.field_write(parsed_impl, "x@ptr", index));
            lines.push("})".to_string());
            lines.push(String::new());
        }
    }
    lines
}

/// `$`, `[[`, `names()`, `as.list()`, completion and the two replacements for
/// an S7 class with `s7(field_syntax)`. They read and write the object's S7
/// properties, so getters, setters, validators, `#[r_data]` fields and the
/// properties of a subclass all take part; only `.ptr` stays hidden. The S7
/// setter decides whether a property can be assigned.
///
/// S3 methods, which come before S7's own refusals (`$.S7_object`). The
/// wrapper writer also registers them for `pkg::Class`, the class attribute.
/// They are registered for a `noexport` class too, as `S7::method<-` registers
/// its other methods: unregistered, R would find them nowhere.
pub(super) fn s7_field_methods(parsed_impl: &ParsedImpl, on_page: bool) -> Vec<String> {
    const FIELD: &str = ".miniextendr_s7_field";
    let class_name = parsed_impl.class_name();
    let x = ("x", "An object.");
    let name = ("name", "A property name, exactly.");
    let i = (
        "i",
        "A property name, exactly, or its position in `names(x)`.",
    );
    let dots = ("...", "Unused.");
    let exact = ("exact", "Ignored: names always match exactly.");
    let value = ("value", "The new value, which the property's setter takes.");
    let pattern = (
        "pattern",
        "A regular expression; the names matching it are the completions.",
    );
    let mut lines = vec![format!(
        "# Field syntax for the S7 properties of {class_name} (`s7(field_syntax)`)."
    )];
    // Generic, formals, their descriptions, and the body.
    type Method<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)], &'a str);
    let methods: [Method<'_>; 8] = [
        ("names", "x", &[x], ".miniextendr_s7_fields(x)"),
        (
            "$",
            "x, name",
            &[x, name],
            "S7::prop(x, {FIELD}(x, name, environment()))",
        ),
        (
            "[[",
            SUBSET_FORMALS,
            &[x, i, dots, exact],
            "S7::prop(x, {FIELD}(x, i, environment()))",
        ),
        (
            "as.list",
            AS_LIST_FORMALS,
            &[x, dots],
            "S7::props(x, .miniextendr_s7_fields(x))",
        ),
        (
            "$<-",
            "x, name, value",
            &[x, name, value],
            "S7::prop(x, {FIELD}(x, name, environment())) <- value\nx",
        ),
        (
            "[[<-",
            SUBSET_ASSIGN_FORMALS,
            &[x, i, dots, value],
            "S7::prop(x, {FIELD}(x, i, environment())) <- value\nx",
        ),
        (
            "utils::.DollarNames",
            "x, pattern = \"\"",
            &[x, pattern],
            "grep(pattern, .miniextendr_s7_fields(x), value = TRUE)",
        ),
        (
            "utils::.AtNames",
            "x, pattern = \"\"",
            &[x, pattern],
            "grep(pattern, .miniextendr_s7_fields(x), value = TRUE)",
        ),
    ];
    for (generic, formals, params, body) in methods {
        let bare = match generic.split_once("::") {
            // `@method` + `@export` would write an unqualified generic.
            Some((_, bare)) => {
                if on_page {
                    lines.extend(page_lines(parsed_impl, params));
                } else {
                    lines.push("#' @noRd".to_string());
                }
                lines.push(format!("#' @exportS3Method {generic} {class_name}"));
                bare
            }
            None => {
                s3_method_doc(&mut lines, parsed_impl, generic, on_page, true, params);
                generic
            }
        };
        lines.push(format!(
            "{} <- function({formals}) {{",
            crate::naming::r_def_name(&format!("{bare}.{class_name}"))
        ));
        if generic.starts_with("[[") {
            lines.push(dots_check(formals, None, "  "));
        }
        for line in body.lines() {
            lines.push(format!("  {}", line.replace("{FIELD}", FIELD)));
        }
        lines.push("}".to_string());
        lines.push(String::new());
    }
    lines
}

/// The field branch at the top of an env class's `$.Class` (and its
/// `[[.Class` alias), ahead of the method lookup: a field wins over a method
/// of the same name, as R6's active bindings do, and a field read doesn't
/// pay for the lookup.
pub(super) fn env_field_branch(parsed_impl: &ParsedImpl) -> Vec<String> {
    let h = Helpers::new(parsed_impl);
    let mut lines = vec![format!(
        "  if (!({})) {{",
        not_a_field_name("name", &h.fields)
    )];
    lines.push(format!("    .val <- {}(self, name)", h.get));
    lines.extend(guard("    "));
    lines.push("    return(.val)".to_string());
    lines.push("  }".to_string());
    lines
}

/// The check in an env class's `$.Class` before it returns `NULL` for a name
/// that is neither a field nor a method: under `restored(refuse =
/// "every_read")` a pointer without its Rust value raises the type's
/// restored error there (#1901). With a `fallback` (#2150) the bare pointer
/// then asks it, after the fields and the methods, so a value of the
/// fallback never hides a method; its `None` reads `NULL`, as an unknown
/// name does.
pub(super) fn env_unknown_name_check(parsed_impl: &ParsedImpl) -> Vec<String> {
    let h = Helpers::new(parsed_impl);
    let mut lines = h.live_check("self", "    ");
    if h.fallback.is_some() {
        lines.push("    if (typeof(self) == \"externalptr\") {".to_string());
        lines.extend(h.fallback_read("self", "name", "      "));
        lines.push("    }".to_string());
    }
    lines
}

/// The `@param name` text of an env class's `$.Class`.
pub(super) fn env_name_param(parsed_impl: &ParsedImpl) -> &'static str {
    if parsed_impl.field_fallback.is_some() {
        "A method or field name, or a name the class's fallback reads."
    } else {
        "A method or field name."
    }
}

/// The load check of an env class with `env(r_data_accessors)`.
pub(super) fn env_load_check(parsed_impl: &ParsedImpl) -> String {
    load_check(parsed_impl, "env")
}

/// `.DollarNames.Class` for an env class with `env(r_data_accessors)`: the
/// fields, then the class's methods (`ls(<Class>)`), since `$` reaches both.
/// Both are static, so a restored object completes to them too, under
/// `refuse = "every_read"` as well (#2218). `on_page` follows the `$.Class`
/// block's gating; the method is always registered, as `$.Class` is.
pub(super) fn env_dollar_names(parsed_impl: &ParsedImpl, on_page: bool) -> Vec<String> {
    let class_name = parsed_impl.class_name();
    let h = Helpers::new(parsed_impl);
    let mut lines = Vec::new();
    dollar_names_doc(&mut lines, parsed_impl, on_page, true);
    lines.push(format!(
        "{} <- function(x, pattern = \"\") {{",
        crate::naming::r_def_name(&format!(".DollarNames.{class_name}"))
    ));
    match h.fallback_names_call("x") {
        // The fallback's names follow the methods, which `$` tries first
        // (#2150).
        Some(call) => lines.extend(Helpers::dollar_names_with_fallback(
            &format!("if (typeof(x) == \"externalptr\") {call}"),
            &format!("{}, ls({class_name})", h.fields),
        )),
        None => lines.push(format!(
            "  grep(pattern, c({}, ls({})), value = TRUE)",
            h.fields, class_name
        )),
    }
    lines.push("}".to_string());
    lines
}

/// `$<-.Class` and its `[[<-.Class` alias for an env class with
/// `env(r_data_accessors)`, refusing every field under `r_data_accessors =
/// "read_only"` (#2268). An env object is a classed pointer, so a name
/// that is not a field raises `miniextendr_no_field`; a list or environment
/// carrying the pointer in `.ptr` writes its own element (`NextMethod()`).
/// `on_page` follows the `$.Class` block's gating; the methods are always
/// registered, as `$.Class` is.
pub(super) fn env_replacement_methods(parsed_impl: &ParsedImpl, on_page: bool) -> Vec<String> {
    let class_name = parsed_impl.class_name();
    let h = Helpers::new(parsed_impl);
    let mut lines = Vec::new();
    let class_lit = format!("\"{}\"", crate::naming::r_string_escape(&class_name));
    let x = ("x", "An object.");
    let value = ("value", value_param(parsed_impl));
    s3_method_doc(&mut lines, parsed_impl, "$<-", on_page, true, &[x, value]);
    lines.push(format!("`$<-.{class_name}` <- function(x, name, value) {{"));
    lines.push(format!("  if ({}) {{", not_a_field_name("name", &h.fields)));
    lines.push(format!(
        "    if (typeof(x) == \"externalptr\" && is.character(name) && length(name) == 1L) {}(name, environment(), {class_lit})",
        h.no_field
    ));
    lines.push("    return(NextMethod())".to_string());
    lines.push("  }".to_string());
    lines.extend(h.field_write(parsed_impl, "x", "name"));
    lines.push("}".to_string());
    s3_method_doc(&mut lines, parsed_impl, "[[<-", on_page, true, &[]);
    lines.push(format!("`[[<-.{class_name}` <- `$<-.{class_name}`"));
    lines
}

/// The generics `s3(r_data_accessors, lookup = "list", list_methods)` adds
/// methods for (#2896).
const LIST_METHODS: &[&str] = &["length", "[", "c", "unlist", "with"];

/// Refuses an impl method on a generic the field methods define: two
/// definitions of `$.Class` (or `setMethod("$", "Class")`) would follow, and
/// the later one would win. The getters-only form generates no `$<-` /
/// `[[<-`, so a hand-written one is the point of it; the read-only form
/// generates refusing ones (#2268); the readers (`$`, `[[`, `names`,
/// `as.list` and `.DollarNames` on S3, `$`, `[[` and `.DollarNames` on S4) are
/// generated in every form, and `list_methods` (#2896) adds
/// [`LIST_METHODS`]. Env classes have no check: their methods are not
/// S3 methods.
pub(super) fn check_collisions(parsed_impl: &ParsedImpl) -> syn::Result<()> {
    if parsed_impl.s7_field_syntax {
        return check_s7_collisions(parsed_impl);
    }
    let writers = parsed_impl.r_data_accessors.writers();
    let generated: &[&str] = match (parsed_impl.class_system, writers) {
        _ if !parsed_impl.r_data_accessors.enabled() => return Ok(()),
        (ClassSystem::S3, true) => &["$", "[[", "names", "as.list", ".DollarNames", "$<-", "[[<-"],
        (ClassSystem::S3, false) => &["$", "[[", "names", "as.list", ".DollarNames"],
        (ClassSystem::S4, true) => &["$", "[[", ".DollarNames", "$<-", "[[<-"],
        (ClassSystem::S4, false) => &["$", "[[", ".DollarNames"],
        _ => return Ok(()),
    };
    let class_name = parsed_impl.class_name();
    for method in parsed_impl.instance_methods() {
        // S3 dispatches an instance method under its generic, else its R
        // name; S4 under its generic, else `s4_<name>`.
        let generic = match parsed_impl.class_system {
            ClassSystem::S3 => method
                .method_attrs
                .generic
                .clone()
                .unwrap_or_else(|| method.r_method_name()),
            _ => match &method.method_attrs.generic {
                Some(generic) => generic.clone(),
                None => continue,
            },
        };
        // A method on another class (`s3(generic = "$", class = "other")`)
        // defines another class's method.
        if method
            .method_attrs
            .class
            .as_deref()
            .is_some_and(|class| class != class_name)
        {
            continue;
        }
        // A signature on another S4 argument, e.g. c(i = "Index"), does
        // not replace the field method on x.
        if parsed_impl.class_system == ClassSystem::S4
            && matches!(generic.as_str(), "[[" | "[[<-")
            && method
                .method_attrs
                .receiver
                .as_deref()
                .is_some_and(|receiver| receiver != "x")
        {
            continue;
        }
        let list_method = parsed_impl.list_methods
            && (LIST_METHODS.contains(&generic.as_str())
                || (generic == "[<-" && parsed_impl.r_data_accessors.setters()));
        if !list_method && !generated.contains(&generic.as_str()) {
            continue;
        }
        let system = if parsed_impl.class_system == ClassSystem::S3 {
            "s3"
        } else {
            "s4"
        };
        let advice = if writers && generic.ends_with("<-") {
            format!(
                " To write the fields with your own replacement methods, use the getters-only \
                 form `{system}(r_data_accessors = \"get\")`, which generates no `$<-` / `[[<-`."
            )
        } else {
            String::new()
        };
        let option = if list_method {
            "list_methods"
        } else {
            "r_data_accessors"
        };
        return Err(syn::Error::new_spanned(
            &method.ident,
            format!(
                "`{}` defines the `{generic}` method of `{class_name}`, which \
                 `{system}({option})` generates for the `#[r_data]` fields: the class \
                 would get two `{generic}` methods. Remove the method or the option.{advice}",
                method.ident
            ),
        ));
    }
    Ok(())
}

/// The generics [`s7_field_methods`] writes methods for. An S7 method on one
/// of them would win over the S3 method without a word, and disagree with the
/// others about the fields.
fn check_s7_collisions(parsed_impl: &ParsedImpl) -> syn::Result<()> {
    const GENERATED: &[&str] = &[
        "$",
        "[[",
        "$<-",
        "[[<-",
        "names",
        "as.list",
        ".DollarNames",
        ".AtNames",
    ];
    for method in parsed_impl.instance_methods() {
        let attrs = &method.method_attrs;
        let generic = match (&attrs.as_coercion, &attrs.generic) {
            (Some(target), _) => target.generic.to_string(),
            (None, Some(generic)) => generic.clone(),
            (None, None) => method.r_method_name(),
        };
        // `other::names` is another generic.
        let bare = generic
            .strip_prefix("base::")
            .or_else(|| generic.strip_prefix("utils::"))
            .unwrap_or(&generic);
        let property = attrs.s7.getter || attrs.s7.setter;
        if !property && GENERATED.contains(&bare) {
            return Err(syn::Error::new_spanned(
                &method.ident,
                format!(
                    "`{}` defines the `{bare}` method of `{}`, which `s7(field_syntax)` generates \
                     for the properties. Remove the method or the option.",
                    method.ident,
                    parsed_impl.class_name()
                ),
            ));
        }
    }
    Ok(())
}

/// The impl's field fallback (#2150): a Rust callback for the S3 reader,
/// `C_<crate>__mx_rdata_fallback_<Type>(x, name, none)` for S4 and env, and
/// `fallback_names = "Self::g"` as `C_<crate>__mx_rdata_names_<Type>(x)`.
/// Nothing without a fallback.
///
/// They are the sidecar getters' kind (`externalptr_derive`): no call slot
/// (#344, #348), the body under `with_r_unwind_protect`, so a panic or the
/// function's own `rust_error!(class = ...)` reaches R as a tagged condition
/// the method raises on its call, and the deferred conditions signalled at
/// the call. They borrow the value through `SidecarReceiver::borrow`, as a struct
/// field's getter does: a restored pointer raises the type's restored error
/// before the function runs, a pointer of another type the receiver error,
/// and a running method holding the value mutably
/// `miniextendr_borrow_conflict`.
///
/// For S4 and env, `none` represents `None`: the method passes its own frame, which the
/// entry returns untouched, so the entry holds no R value across an
/// allocation and the method tells `None` from any value with
/// `identical()`. `Some(v)` converts `v` with `IntoR`, so `Some(None)` of an
/// `Option<Option<i32>>` reads `NA`. The names entry gives `character(0)`
/// for a pointer without its Rust value, since `.DollarNames()` never
/// raises; a live one calls the function on the value.
///
/// The paths resolve a leading `Self` to the impl's type, since the entries
/// are free functions; a function of the wrong signature is reported at the
/// attribute's string.
pub(super) fn fallback_c_entries(
    parsed_impl: &ParsedImpl,
    calls: &mut Vec<proc_macro2::TokenStream>,
) -> proc_macro2::TokenStream {
    use quote::{format_ident, quote, quote_spanned};

    let Some(fallback) = &parsed_impl.field_fallback else {
        return proc_macro2::TokenStream::new();
    };
    let ty = &parsed_impl.type_ident;
    let type_name = crate::naming::ident_name(ty);
    let cfg_attrs = &parsed_impl.cfg_attrs;
    let path = |lit: &syn::LitStr| {
        let mut path: syn::Path = lit
            .parse()
            .expect("the impl attribute parser checked the path");
        crate::util::resolve_self(&mut path, ty);
        path
    };

    let get = path(&fallback.get);
    let span = fallback.get.span();
    // The `Option` and the conversion are spanned at the attribute's string,
    // so a function that returns no `Option`, or an `Option` of a type
    // without `IntoR`, is reported there. A failed conversion raises the
    // classed `result_err` condition (#2272).
    let conversion = crate::c_wrapper_builder::return_conversion_at(
        &quote!(v),
        &quote!(::core::option::Option::None),
        span,
    );
    let mut entries = if parsed_impl.class_system == ClassSystem::S3 {
        // S3 calls the fallback within the native read. `None` is distinct
        // from a successful `Some(NULL)`, without an R sentinel.
        let read = quote_spanned! {span=>
            match #get(__mx_value, __mx_name) {
                ::core::option::Option::Some(v) => ::core::option::Option::Some(#conversion),
                ::core::option::Option::None => ::core::option::Option::None,
            }
        };
        quote! {
            #(#cfg_attrs)*
            impl #ty {
                #[doc(hidden)]
                pub(crate) const __MX_FIELD_FALLBACK: ::core::option::Option<::miniextendr_api::externalptr::SidecarFallback<Self>> =
                    ::core::option::Option::Some(|__mx_value, __mx_name| #read);
            }
        }
    } else {
        let value = quote_spanned! {span=>
            match #get(__mx_value, &__mx_name) {
                ::core::option::Option::Some(v) => #conversion,
                ::core::option::Option::None => none,
            }
        };
        let c_ident = format_ident!("{}", crate::naming::sidecar_fallback_c_name(&type_name));
        calls.push(crate::call_method_def::call_method_def_value(&c_ident, 3));
        let doc = format!(
            "Generated fallback of the field methods of Rust type `{type_name}` (`fallback = {:?}`).",
            fallback.get.value()
        );
        quote! {
            #(#cfg_attrs)*
            #[doc = #doc]
            #[unsafe(no_mangle)]
            #[allow(non_snake_case)]
            unsafe extern "C-unwind" fn #c_ident(
                x: ::miniextendr_api::SEXP,
                name: ::miniextendr_api::SEXP,
                none: ::miniextendr_api::SEXP,
            ) -> ::miniextendr_api::SEXP {
                let __miniextendr_deferred_mark = ::miniextendr_api::deferred_condition::mark();
                let __miniextendr_value = ::miniextendr_api::unwind_protect::with_r_unwind_protect(
                    || {
                        // The readers pass one name, a string.
                        let __mx_name: ::std::string::String =
                            match ::miniextendr_api::TryFromSexp::try_from_sexp(name) {
                                ::core::result::Result::Ok(name) => name,
                                ::core::result::Result::Err(err) => {
                                    ::core::panic!("the field fallback takes one name: {err}")
                                }
                            };
                        let __mx_owner = unsafe { ::miniextendr_api::externalptr::SidecarReceiver::<#ty>::resolve(x) };
                        let __mx_data = __mx_owner.borrow();
                        let __mx_value: &#ty = &__mx_data;
                        #value
                    },
                    ::core::option::Option::None,
                );
                unsafe {
                    ::miniextendr_api::deferred_condition::finish(
                        __miniextendr_deferred_mark,
                        __miniextendr_value,
                        ::core::option::Option::None,
                    )
                }
            }
        }
    };

    if let Some(names) = &fallback.names {
        let names_path = path(names);
        let span = names.span();
        let value = quote_spanned! {span=>
            let __mx_names: ::std::vec::Vec<::std::string::String> = #names_path(__mx_value);
        };
        let names_sexp = crate::c_wrapper_builder::return_conversion(
            &quote!(__mx_names),
            &quote!(::core::option::Option::None),
        );
        let c_ident = format_ident!(
            "{}",
            crate::naming::sidecar_fallback_names_c_name(&type_name)
        );
        calls.push(crate::call_method_def::call_method_def_value(&c_ident, 1));
        let doc = format!(
            "Generated completions of the field fallback of Rust type `{type_name}` \
             (`fallback_names = {:?}`).",
            names.value()
        );
        entries.extend(quote! {
            #(#cfg_attrs)*
            #[doc = #doc]
            #[unsafe(no_mangle)]
            #[allow(non_snake_case)]
            unsafe extern "C-unwind" fn #c_ident(
                x: ::miniextendr_api::SEXP,
            ) -> ::miniextendr_api::SEXP {
                let __miniextendr_deferred_mark = ::miniextendr_api::deferred_condition::mark();
                let __miniextendr_value = ::miniextendr_api::unwind_protect::with_r_unwind_protect(
                    || {
                        let owner = unsafe { ::miniextendr_api::externalptr::SidecarReceiver::<#ty>::try_resolve(x) };
                        let ::core::option::Option::Some(owner) = owner.filter(|owner| owner.is_live()) else {
                            return ::miniextendr_api::IntoR::into_sexp(::std::vec::Vec::<::std::string::String>::new());
                        };
                        let __mx_data = owner.borrow();
                        let __mx_value: &#ty = &__mx_data;
                        #value
                        #names_sexp
                    },
                    ::core::option::Option::None,
                );
                unsafe {
                    ::miniextendr_api::deferred_condition::finish(
                        __miniextendr_deferred_mark,
                        __miniextendr_value,
                        ::core::option::Option::None,
                    )
                }
            }
        });
    }
    entries
}
