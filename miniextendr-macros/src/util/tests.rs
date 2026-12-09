use super::*;

/// The literal parses back to the wrapper text, newline-framed, however
/// many `#` follow a quote in it (#2111).
#[test]
fn raw_literal_holds_quote_hash_runs() {
    let formals = std::collections::BTreeSet::new();
    for text in [
        "plain",
        "line endings\r\ninside\ra comment",
        "#' the last line reads \"# Not shown: sd\".",
        "f <- function(sep = \"#\") sep",
        "\"##\" and \"###x\"",
        "ends with a quote\"",
    ] {
        let literal: syn::LitStr = syn::parse2(r_wrapper_raw_literal(text, &formals))
            .unwrap_or_else(|e| panic!("{text:?}: {e}"));
        assert_eq!(literal.value(), format!("\n{text}\n"));
    }
}

#[test]
fn wrapper_literal_preserves_long_hash_runs() {
    for count in [254, 255, 256] {
        let text = format!("#' quoted delimiter: \"{}", "#".repeat(count));
        let tokens = r_wrapper_raw_literal(&text, &Default::default());
        let spelling = tokens.to_string();
        let hashes = spelling.bytes().skip(1).take_while(|&b| b == b'#').count();
        assert!(hashes <= 255, "Rust raw strings support at most 255 hashes");
        let literal: syn::LitStr = syn::parse2(tokens).unwrap();
        assert_eq!(literal.value(), format!("\n{text}\n"));
    }
}
