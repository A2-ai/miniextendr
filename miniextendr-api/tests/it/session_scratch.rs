//! Exercise the tempfile integration against a live, embedded R session.
#![cfg(all(feature = "tempfile", not(miri)))]

/// Shared R thread for this test process.
use crate::r_test_utils;

use std::path::Path;

use miniextendr_api::{
    TryFromSexp, gc_protect::OwnedProtect, r_str, r_tempdir, r_tempfile, scratch_dir, scratch_file,
};
use r_test_utils::with_r_thread;

/// Compare R's directory and vector recycling with names returned to Rust.
#[test]
fn candidate_names_follow_base_without_creating_files() {
    with_r_thread(|| {
        let root = r_tempdir(false).unwrap();
        assert_eq!(root, r_tempdir(true).unwrap());
        let names = r_tempfile(&["model ", "fit-"], None, &[".result"]).unwrap();
        assert_eq!(names.len(), 2);
        for (name, prefix) in names.iter().zip(["model ", "fit-"]) {
            let path = Path::new(name);
            assert_eq!(path.parent(), Some(root.as_path()));
            assert!(
                path.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with(prefix)
            );
            assert!(name.ends_with(".result"));
            assert!(!path.exists());
        }

        let other = scratch_dir("other-").unwrap();
        let dirs = [root.to_str().unwrap(), other.path().to_str().unwrap()];
        let names = r_tempfile(&["fit-"], Some(&dirs), &[".a", ".b", ".c", ".d"]).unwrap();
        assert_eq!(names.len(), 4);
        for (i, name) in names.iter().enumerate() {
            assert_eq!(Path::new(name).parent(), Some(Path::new(dirs[i % 2])));
            assert!(!Path::new(name).exists());
        }
    });
}

/// Report invalid names together, with positions in each R argument.
#[test]
fn embedded_nuls_are_batched() {
    with_r_thread(|| {
        let error = r_tempfile(&["ok", "a\0b", "c\0d"], Some(&["a\0b"]), &[".a\0b"]).unwrap_err();
        assert_eq!(
            error.message_str(),
            "temporary name arguments contain NUL in pattern[2], pattern[3], tmpdir[1], fileext[1]"
        );
    });
}

/// Base R translates file names to the native encoding before generating them.
#[test]
fn unicode_candidates_in_utf8_sessions() {
    with_r_thread(|| {
        let utf8 = r_str!(r#"isTRUE(l10n_info()[["UTF-8"]])"#).unwrap();
        // SAFETY: protect the result on the R thread before any further calls.
        let utf8 = unsafe { OwnedProtect::new(utf8) };
        if bool::try_from_sexp(utf8.get()).unwrap() {
            let names = r_tempfile(&["λ "], None, &[".résultat"]).unwrap();
            let name = Path::new(&names[0]).file_name().unwrap().to_str().unwrap();
            assert!(name.starts_with("λ "));
            assert!(name.ends_with(".résultat"));
        }
    });
}

/// The original base condition keeps its classes and localized message.
#[test]
fn empty_name_inputs_keep_the_base_condition() {
    with_r_thread(|| {
        for error in [
            r_tempfile(&[], None, &[""]).unwrap_err(),
            r_tempfile(&["file"], Some(&[]), &[""]).unwrap_err(),
            r_tempfile(&["file"], None, &[]).unwrap_err(),
        ] {
            let Some(miniextendr_api::condition::ConditionParent::R(parent)) = error.parent()
            else {
                panic!("expected the original R condition");
            };
            assert_eq!(error.message_str(), parent.message());
            assert!(parent.classes().iter().any(|class| class == "error"));
        }
    });
}

/// Both resources stay under R's root and support checked or automatic cleanup.
#[test]
fn owners_clean_up_files_and_nested_directories() {
    with_r_thread(|| {
        let root = r_tempdir(false).unwrap();
        for explicit in [false, true] {
            let file = scratch_file("λ ").unwrap();
            let dir = scratch_dir("λ ").unwrap();
            let paths = [file.path().to_owned(), dir.path().to_owned()];
            assert!(paths[0].is_file());
            assert!(paths[1].is_dir());
            for path in &paths {
                assert_eq!(path.parent(), Some(root.as_path()));
                assert!(
                    path.file_name()
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .starts_with("λ ")
                );
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
                }
            }
            std::fs::write(dir.path().join("child"), b"scratch").unwrap();
            if explicit {
                file.close().unwrap();
                dir.close().unwrap();
            } else {
                drop((file, dir));
            }
            assert!(paths.iter().all(|path| !path.exists()));
        }
    });
}

/// A prefix cannot select another directory, a drive or a stream.
#[test]
fn scratch_prefixes_are_single_components() {
    with_r_thread(|| {
        for prefix in [".", "..", "a/b", "a\\b", "C:outside", "a\0b"] {
            for error in [
                scratch_file(prefix).unwrap_err(),
                scratch_dir(prefix).unwrap_err(),
            ] {
                assert!(error.message_str().contains("file name prefix"));
            }
        }
    });
}

/// Workers only need the owned handles, with no R calls during use or drop.
#[test]
fn workers_can_use_owners_but_cannot_call_r() {
    let (file, dir) = with_r_thread(|| (scratch_file("").unwrap(), scratch_dir("").unwrap()));
    let file_path = file.path().to_owned();
    let dir_path = dir.path().to_owned();
    assert!(std::panic::catch_unwind(|| r_tempdir(false)).is_err());
    std::fs::write(dir.path().join("part"), b"work").unwrap();
    file.as_file().sync_all().unwrap();
    drop((file, dir));
    assert!(!file_path.exists());
    assert!(!dir_path.exists());
}
