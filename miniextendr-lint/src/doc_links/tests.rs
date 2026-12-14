use super::*;

fn links(doc: &[&str]) -> Vec<(String, String, bool)> {
    let attrs: Vec<Attribute> = doc.iter().map(|l| syn::parse_quote!(#[doc = #l])).collect();
    let mut links = DocLinks::default();
    links.collect(&attrs, true);
    links
        .packages
        .into_iter()
        .map(|l| (l.written, l.pkg, l.leading_prose))
        .collect()
}

#[test]
fn finds_every_link_form_and_skips_the_rest() {
    let found = links(&[
        " See [`Sources::prepare`] and [Type::method()].",
        " [text][dplyr::bind_rows], [t][crate::x], [`a::b::c`], [x](y::z)",
        " `[code::span]` and \\[esc::aped] and [plain]",
    ]);
    let pkgs: Vec<_> = found.iter().map(|f| f.1.as_str()).collect();
    assert_eq!(pkgs, ["Sources", "Type", "dplyr"]);
    assert!(found.iter().all(|f| f.2), "all leading prose");
}

#[test]
fn skips_code_tags_fences_and_lines_after_single_line_tags() {
    let found = links(&[
        " Unclosed code span `",
        " @details Use [aa::b] here",
        " and [cc::d] there. `",
        "",
        " [mm::n] here. `",
        " ```",
        " [ee::f]",
        " ```",
        " [oo::p] there.",
        " @examples",
        " [gg::h]",
        " @export",
        " Rust callers: [ii::j]",
        " @param x see [kk::l]",
    ]);
    let pkgs: Vec<_> = found.iter().map(|f| f.1.as_str()).collect();
    assert_eq!(pkgs, ["aa", "cc", "mm", "oo", "kk"]);
    assert!(found.iter().all(|f| !f.2), "all in tags");
}

#[test]
fn only_bare_r_calls_in_prose_are_candidates() {
    let doc = [
        " See [print.data.frame()] or [utils::head()] and [.helper_2()].",
        " [Self::x] [self::x()] [crate::x()] [my_mod::x()] [a::b::c()] [`Foo`] [`foo()`]",
        " [text][base::head()] [name()][target] [fn()](url) [other()][]",
        r" \[literal()] and `[code()]` and ``[escaped()]``",
        " `code across",
        " [spans()]` and [real()]",
        " ````r",
        " ```",
        " [fenced()]",
        " ````",
        " [name] [not an R name()] [123()] [fun(x)]",
        " @details [details()]",
        " [continuation()]",
        " @examples [sample()]",
    ];
    let attrs: Vec<Attribute> = doc.iter().map(|l| syn::parse_quote!(#[doc = #l])).collect();
    let mut links = DocLinks::default();
    links.collect(&attrs, true);
    let found: Vec<_> = links
        .prose_calls
        .iter()
        .map(|(call, _)| call.as_str())
        .collect();
    assert_eq!(
        found,
        [
            "[print.data.frame()]",
            "[utils::head()]",
            "[.helper_2()]",
            "[real()]"
        ]
    );
}
