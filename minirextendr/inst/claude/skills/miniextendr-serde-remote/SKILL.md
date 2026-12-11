---
name: miniextendr-serde-remote
description: Use when projecting an external Rust type with private fields into an R record through Serde remote derive and public getters.
---

# Borrow an upstream value for R

Enable the framework's `serde` feature. Check the upstream crate for an existing Serde implementation and use it directly with `miniextendr_api::serde::{to_r, from_r}` when its representation fits. For a live file, cursor or matcher, keep the resource in its native owner and serialize a snapshot while borrowing it.

This projection reads the original spelling from an `ignore::gitignore::Glob` held by a matcher. The Rust alias makes the lifetime of the getter result available to the derive.

```rust
use ignore::gitignore::Glob;
use miniextendr_api::serde_crate::Serialize;

/// A matched rule whose owner outlives the conversion.
type Rule<'a> = &'a Glob;

/// Fields exposed in the R record.
#[derive(Serialize)]
#[serde(remote = "Rule", crate = "miniextendr_api::serde_crate")]
struct RuleDef<'a> {
    /// Glob text as supplied in the ignore file.
    #[serde(getter = "Glob::original")]
    original: &'a str,
}

/// Serialize the borrowed rule directly with the framework's R serializer.
#[derive(Serialize)]
#[serde(transparent, crate = "miniextendr_api::serde_crate")]
struct MatchedRule<'a>(
    /// Original rule borrowed for the duration of serialization.
    #[serde(with = "RuleDef")]
    &'a Glob,
);
```

Pass `&MatchedRule(glob)` to `to_r` on the R thread. For a remote input, implement deserialization only when a public constructor or builder can recreate the value and validate its invariants. When deserializing private fields, Serde needs a conversion from the remote definition into the upstream type. For fallible validation, deserialize a separate input and use the upstream builder or a checked conversion before exposing the value. Exercise the returned R fields on the result of a real upstream operation and test the errors from invalid inputs.

[Serde remote derive](https://serde.rs/remote-derive.html)
