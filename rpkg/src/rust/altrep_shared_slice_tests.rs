//! `Rc<[T]>` / `Arc<[T]>` ALTREP fixtures for `test-altrep-shared-slices.R`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use miniextendr_api::{Altrep, miniextendr};

// region: Shared slice ALTREP fixtures

thread_local! {
    static HELD: RefCell<Option<Rc<[i32]>>> = const { RefCell::new(None) };
}

/// An `Rc<[i32]>` ALTREP whose allocation Rust shares too: a clone stays in
/// a thread-local, read back by `shared_slice_held()`.
#[miniextendr(noexport)]
pub fn shared_slice_int() -> Altrep<Rc<[i32]>> {
    let owner: Rc<[i32]> = Rc::from([1, 2, 3]);
    HELD.with_borrow_mut(|held| *held = Some(Rc::clone(&owner)));
    Altrep(owner)
}

/// The values of the clone `shared_slice_int()` kept.
// `HELD` is per thread: read it on the thread `shared_slice_int()` wrote it.
#[miniextendr(noexport)]
pub fn shared_slice_held() -> Vec<i32> {
    HELD.with_borrow(|held| held.as_deref().expect("shared_slice_int() ran").to_vec())
}

/// An `Arc<[String]>` ALTREP.
#[miniextendr(noexport)]
pub fn shared_slice_strings() -> Altrep<Arc<[String]>> {
    Altrep(Arc::from([
        String::from("a"),
        String::from("b"),
        String::from("c"),
    ]))
}

/// An `Arc<[bool]>` ALTREP.
#[miniextendr(noexport)]
pub fn shared_slice_logicals() -> Altrep<Arc<[bool]>> {
    Altrep(Arc::from([true, false]))
}
// endregion

// region: Snapshot fields

/// A generation of a growable Rust vector. Only the producer can resize it.
#[derive(Altrep)]
pub struct RollSnapshot(Rc<Vec<i32>>);

/// Snapshot a generation, then grow and drop the producer before R reads it.
#[miniextendr(noexport)]
pub fn altrep_roll_snapshot() -> RollSnapshot {
    let mut rolls = Rc::new(vec![1, 2, 3]);
    let snapshot = RollSnapshot(Rc::clone(&rolls));
    Rc::make_mut(&mut rolls).push(4);
    snapshot
}

/// Family derives use the same snapshot policy as the bare derive.
#[derive(miniextendr_api::AltrepInteger)]
pub struct ScoreSnapshot(Arc<[i32]>);

/// Three scores backed by an immutable shared slice.
#[miniextendr(noexport)]
pub fn altrep_score_snapshot() -> ScoreSnapshot {
    ScoreSnapshot(Arc::from([1, 2, 3]))
}

/// A snapshot with a lazily filled R string cache.
#[derive(Altrep)]
pub struct WordSnapshot(Arc<Vec<String>>);

/// Three strings shared until R requests individual elements or a pointer.
#[miniextendr(noexport)]
pub fn altrep_word_snapshot() -> WordSnapshot {
    WordSnapshot(Arc::new(vec!["a".into(), "b".into(), "c".into()]))
}
// endregion
