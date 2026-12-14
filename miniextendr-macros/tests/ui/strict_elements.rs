//! Nested markers have exactly one policy and one optionality spelling.
#![allow(dead_code)]
use miniextendr_macros::miniextendr;

#[miniextendr]
fn opposite(#[miniextendr(coerce)] x: Vec<Strict<i64>>) {}

#[miniextendr]
fn denied(#[miniextendr(no_strict)] x: Vec<Strict<Option<usize>>>) {}

#[miniextendr]
fn repeated(x: Strict<Vec<Strict<i64>>>) {}

#[miniextendr]
fn optional(x: Vec<Option<Strict<u64>>>) {}

#[miniextendr]
fn optional_return() -> Vec<Option<Strict<i64>>> { todo!() }

#[miniextendr]
fn unsupported(x: Vec<Strict<i32>>) {}

#[miniextendr]
fn nested_return() -> Vec<Strict<Vec<i64>>> { todo!() }

#[miniextendr]
fn wrong_order(x: Lax<Vec<Strict<u64>>>) {}

fn main() {}
