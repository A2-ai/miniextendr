test_that("native link flags keep target paths, frameworks and library order", {
  helper <- new.env(parent = globalenv())
  sys.source(system.file("templates/rpkg/tools/cargo-native.R", package = "minirextendr"), helper)
  expect_equal(helper$library_dirs(c("-L", "/first provider", "-L/second", "-lm", "-L/first provider")),
               c("/first provider", "/second"))
  script <- function(out, paths) sprintf(
    '{"reason":"build-script-executed","out_dir":"%s","linked_paths":[%s]}',
    out, paste(sprintf('"%s"', paths), collapse = ","))
  target <- "aarch64-apple-darwin"
  messages <- c(
    script("/cache/debug/build/host/out", "native=/host"),
    script(paste0("/cache/", target, "/debug/build/sys/hash/out"),
           c("native=/package libs", "framework=/SDK", "crate=/rust")),
    script(paste0("/cache/", target, "/debug/build/other-hash/out"), "native=/package libs"),
    '{"message":"native-static-libs: -lz -framework Accelerate -lx -ly -lx -lR -lSystem"}'
  )
  expect_equal(helper$native_response(messages, target, ""),
               sprintf('"%s"', c("-L/package libs", "-F/SDK", "-lz", "-framework",
                                  "Accelerate", "-lx", "-ly", "-lx")))
  messages <- c(sub("-ly -lx", "-ly -lobsolete_fortran -lx", messages, fixed = TRUE),
    '{"reason":"compiler-artifact","package_id":"r-src-id","target":{"name":"r_src"}}',
    sprintf(paste0('{"reason":"build-script-executed","package_id":"r-src-id",',
                   '"out_dir":"/cache/%s/debug/build/r-src/out","linked_paths":["native=/obsolete"],',
                   '"linked_libs":["dylib=obsolete_fortran"]}'), target))
  expect_equal(helper$native_response(messages, target, "", c("-framework", "Accelerate", "-ly")),
               sprintf('"%s"', c("-L/package libs", "-F/SDK", "-lz", "-lx", "-lx")))
})

test_that("a downstream build script and R link the selected native providers", {
  skip_on_cran()
  skip_if_no_local_repo()
  for (tool in c("autoconf", "cargo", "bash", "make"))
    skip_if_not(nzchar(Sys.which(tool)), paste("needs", tool))
  root <- normalizePath(withr::local_tempdir(), winslash = "/")
  pkg <- file.path(root, "mxnative")
  lib <- file.path(root, "library")
  dir.create(lib)
  api <- normalizePath(file.path(find_miniextendr_repo(), "miniextendr-api"), winslash = "/")
  usethis::local_project(root, force = TRUE, setwd = FALSE, quiet = TRUE)
  suppressMessages(create_miniextendr_package(pkg, open = FALSE, rstudio = FALSE))
  crate <- file.path(pkg, "src/rust")
  codec <- file.path(crate, "codec")
  dir.create(codec)
  writeLines("useDynLib(mxnative, .registration = TRUE)", file.path(pkg, "NAMESPACE"))
  writeLines(c("[package]", 'name = "mxnative"', 'version = "0.1.0"', 'edition = "2024"',
               "build = false", "[workspace]", "[lib]", 'path = "lib.rs"',
               'crate-type = ["staticlib"]', "[features]", "r-system-libs = []",
               "[dependencies]", sprintf('miniextendr-api = { path = "%s" }', api),
               'codec = { path = "codec", optional = true }', "[profile.dev]", "codegen-units = 1"),
             file.path(crate, "Cargo.toml"))
  writeLines(c("miniextendr_api::miniextendr_init!();", '#[cfg(feature = "codec")]',
               "#[miniextendr_api::miniextendr]", "pub fn checksum() -> String { codec::checksum() }"),
             file.path(crate, "lib.rs"))
  writeLines(c("[package]", 'name = "codec"', 'version = "0.1.0"', 'edition = "2024"',
               "[lib]", 'path = "lib.rs"', "[dependencies]", 'libz-sys = "1"',
               "[build-dependencies]", 'cc = "1"'), file.path(codec, "Cargo.toml"))
  writeLines(c('#include <zlib.h>', "int mx_version(void) { return ZLIB_VERNUM; }"),
             file.path(codec, "version.c"))
  # This static archive deliberately stays outside Rust's archive. Its unique
  # name and directory with spaces make a missing R link argument observable.
  writeLines(c("use std::{env, fs, path::PathBuf};", "fn main() {",
    '    assert_eq!(env::var("TARGET"), env::var("MINIEXTENDR_R_TARGET"));',
    '    assert!(env::var("MINIEXTENDR_R_CPPFLAGS").unwrap().lines().any(|f| f.contains("include")));',
    '    let include = PathBuf::from(env::var("DEP_Z_INCLUDE").unwrap());',
    '    assert!(include.join("zlib.h").is_file());',
    '    let lib = PathBuf::from(env::var("OUT_DIR").unwrap()).join("private libs");',
    '    fs::create_dir_all(&lib).unwrap();',
    '    cc::Build::new().file("version.c").include(include).out_dir(&lib)',
    '        .cargo_metadata(false).compile("mxversion");',
    '    println!("cargo::rustc-link-search=native={}", lib.display());',
    '    println!("cargo::rustc-link-lib=static:-bundle=mxversion");', "}"),
    file.path(codec, "build.rs"))
  writeLines(c('unsafe extern "C" { fn mx_version() -> i32; }', "pub fn checksum() -> String {",
               '    assert!(unsafe { mx_version() } > 0);',
               '    format!("{:08x}", unsafe { libz_sys::crc32(0, b"123456789".as_ptr(), 9) })', "}"),
             file.path(codec, "lib.rs"))

  withr::local_envvar(c(CARGO_PROFILE = "dev", CARGO_TARGET_DIR = file.path(root, "target"),
                        CARGO_BUILD_TARGET = NA, RUST_TOOLCHAIN = NA,
                        R_LIBS = paste(.libPaths(), collapse = .Platform$path.sep)))
  install <- function(features) {
    withr::local_envvar(CARGO_FEATURES = features)
    log <- tempfile(tmpdir = root)
    status <- system2(file.path(R.home("bin"), "R"), c("CMD", "INSTALL", "--no-byte-compile",
                      "-l", shQuote(lib), shQuote(pkg)), stdout = log, stderr = log)
    if (status != 0L) stop(paste(readLines(log, warn = FALSE), collapse = "\n"))
  }
  expect_equal(withr::with_dir(pkg, system2("autoconf")), 0L)
  rsp <- file.path(pkg, "rust-target/native-libs.rsp")
  install("")
  expect_false(file.exists(rsp))
  install("r-system-libs")
  expect_false('"-lz"' %in% readLines(rsp))
  install("r-system-libs,codec")
  flags <- readLines(rsp)
  expect_true(all(c('"-lz"', '"-lmxversion"') %in% flags))
  expect_true(any(endsWith(flags, 'private libs"')))
  timestamp <- file.mtime(rsp)
  install("r-system-libs,codec")
  expect_identical(readLines(rsp), flags)
  expect_equal(file.mtime(rsp), timestamp)
  package <- basename(pkg)
  probe <- loadNamespace(package, lib.loc = lib)
  on.exit(unloadNamespace(package), add = TRUE)
  expect_equal(probe$checksum(), "cbf43926")
})
