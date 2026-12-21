//! A third-party-style owner; neither the owner nor its nested field is Clone.
use miniextendr_api::{ExternalPtr, Projection, SliceView, miniextendr};

pub struct Chapter {
    name: String,
    scores: Vec<i32>,
}

#[derive(ExternalPtr)]
pub struct Book {
    chapter: Chapter,
    words: Vec<String>,
}

/// Construct a book containing nested, unshared Rust fields.
#[miniextendr(noexport)]
pub fn projection_book() -> ExternalPtr<Book> {
    ExternalPtr::new(Book {
        chapter: Chapter {
            name: "old".into(),
            scores: vec![1, 2, 3],
        },
        words: vec!["a".into(), "b".into(), "c".into()],
    })
}

/// A read-only handle that follows the current chapter.
#[miniextendr(noexport)]
pub fn projection_chapter(book: ExternalPtr<Book>) -> Projection<Book, Chapter> {
    book.project(|book| &book.chapter)
}

/// Read the current chapter name, not a string saved when the handle was created.
#[miniextendr(noexport)]
pub fn projection_name(chapter: &Projection<Book, Chapter>) -> String {
    chapter.with(|chapter| chapter.name.clone())
}

/// Return a snapshot of the nested scores.
#[miniextendr(noexport)]
pub fn projection_scores(book: ExternalPtr<Book>) -> SliceView<Book, i32> {
    book.slice_view(|book| &book.chapter.scores)
}

/// A snapshot with a lazily filled string cache.
#[miniextendr(noexport)]
pub fn projection_words(book: ExternalPtr<Book>) -> SliceView<Book, String> {
    book.slice_view(|book| &book.words)
}

/// Replace both fields after detaching old snapshots.
#[miniextendr(noexport)]
pub fn projection_replace(book: &mut Book) {
    book.chapter = Chapter {
        name: "new".into(),
        scores: vec![10, 20, 30, 40],
    };
    book.words.clear();
}

/// Read a dependent handle while a mutable receiver is active.
#[miniextendr(noexport)]
pub fn projection_conflict(_book: &mut Book, chapter: &Projection<Book, Chapter>) -> String {
    chapter.with(|chapter| chapter.name.clone())
}

/// Move the book out of its external pointer.
#[miniextendr(noexport)]
pub fn projection_consume(book: ExternalPtr<Book>) -> String {
    ExternalPtr::into_inner(book).chapter.name
}
