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
  # A separate dependency may request LAPACK while our package selects only BLAS.
  note <- '{"message":"native-static-libs: -lRblas -lRlapack -lm"}'
  expect_identical(helper$native_response(note, target, "", "-lRblas", supplies_lapack = FALSE),
                   c('"-lRlapack"', '"-lm"'))
})

test_that("the help choices match the catalogue and fresh scaffolds opt in explicitly", {
  catalogue <- r_system_libraries()
  expect_equal(catalogue[c("zlib", "blas", "lapack")],
               c(zlib = "libz-sys@1", blas = "blas-sys@0.9", lapack = "lapack-sys@0.15"))
  expect_identical(eval(formals(use_r_system_deps)$libraries), c(names(catalogue), "all"))
  expect_error(use_r_system_deps(), "Select one or more.*zlib.*lapack.*all")
  expect_error(use_r_system_deps(c("zlib", "z", "bad")), "z, bad")
  root <- system.file("templates", package = "minirextendr")
  for (layout in c("rpkg", "monorepo/rpkg")) {
    manifest <- readLines(file.path(root, layout, "Cargo.toml.tmpl"))
    expect_identical(grep("^r-system-", manifest, value = TRUE), "r-system-libs = []")
    expect_false(any(grepl("r-system-", grep("^default =", manifest, value = TRUE))))
  }
})

test_that("the R scaffolder preserves existing bindings and an author's other fields", {
  skip_if_not(nzchar(Sys.which("cargo")))
  skip_if_not_installed("jsonlite")
  root <- withr::local_tempdir()
  pkg <- file.path(root, "rpkg")
  rust <- file.path(pkg, "src/rust")
  dir.create(rust, recursive = TRUE)
  desc <- file.path(pkg, "DESCRIPTION")
  writeLines(c("Package: selectlibs", "Version: 0.1.0", "Title: Select libraries"), desc)
  file.create(file.path(pkg, "NAMESPACE"))
  writeLines("dnl CARGO_FEATURES Config/miniextendr/SystemLibs", file.path(pkg, "configure.ac"))
  writeLines("pub fn test() {}", file.path(rust, "lib.rs"))
  manifest <- file.path(rust, "Cargo.toml")
  writeLines(c("[package]", 'name="selectlibs"', 'version="0.1.0"', 'edition="2024"',
               "[workspace]", "[lib]", 'path="lib.rs"', "[features]", 'default = ["mine"]',
               "mine = []", "[dependencies]",
               'compression = { package="libz-sys", version="=1.1.22", features=["static"] }'), manifest)
  before <- readLines(manifest)
  expect_error(use_r_system_deps(c("unknown1", "unknown2"), path = root), "unknown1, unknown2")
  expect_identical(readLines(manifest), before)
  expect_identical(use_r_system_deps("zlib", path = root), "zlib")
  after <- readLines(manifest)
  expect_true(all(before %in% after))
  expect_true('r-system-zlib = []' %in% after)
  expect_identical(use_r_system_deps("zlib", path = root), "zlib")
  expect_identical(readLines(manifest), after)
  expect_identical(mx_desc_get_field("Title", desc)[[1L]], "Select libraries")
  expect_identical(use_r_system_deps("pcr", path = pkg, add_crates = FALSE), c("zlib", "pcre2"))
  expect_identical(unname(mx_desc_get_field("Config/miniextendr/SystemLibs", desc)), "zlib, pcre2")
  expect_false(any(grepl("pcre2-sys", readLines(manifest), fixed = TRUE)))

  # A failed cargo add may already have written the manifest and lock.
  lock <- file.path(rust, "Cargo.lock")
  original_manifest <- readLines(manifest)
  local_mocked_bindings(cargo_add = function(...) {
    writeLines("unfinished", manifest)
    writeLines("unfinished", lock)
    stop("cargo resolution failed")
  })
  expect_error(use_r_system_deps("zstd", path = pkg), "cargo resolution failed")
  expect_identical(readLines(manifest), original_manifest)
  expect_false(file.exists(lock))
  expect_identical(unname(mx_desc_get_field("Config/miniextendr/SystemLibs", desc)), "zlib, pcre2")
  expect_identical(use_r_system_deps("all", path = pkg, add_crates = FALSE), "all")
  expect_identical(unname(mx_desc_get_field("Config/miniextendr/SystemLibs", desc)), "all")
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
               "[lib]", 'path = "lib.rs"', "[dependencies]", 'libz-sys = "1"', 'bzip2-sys = "0.1"',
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
  install <- function(features = NA_character_) {
    withr::local_envvar(CARGO_FEATURES = features)
    log <- tempfile(tmpdir = root)
    status <- system2(file.path(R.home("bin"), "R"), c("CMD", "INSTALL", "--no-byte-compile",
                      "-l", shQuote(lib), shQuote(pkg)), stdout = log, stderr = log)
    if (status != 0L) stop(paste(readLines(log, warn = FALSE), collapse = "\n"))
    readLines(log, warn = FALSE)
  }
  expect_equal(withr::with_dir(pkg, system2("autoconf")), 0L)
  rsp <- file.path(pkg, "rust-target/native-libs.rsp")
  install("")
  expect_false(file.exists(rsp))
  install("r-system-libs")
  expect_false('"-lz"' %in% readLines(rsp))
  # Both C libraries are in the same transitive graph. Select only zlib.
  use_r_system_deps("zlib", path = pkg, add_crates = FALSE)
  install()
  expect_true(any(grepl("r-system-zlib", readLines(file.path(pkg, "tools/cargo-features")), fixed = TRUE)))
  single <- install("codec")
  expect_true(any(grepl("r-system-libs: z from", single, fixed = TRUE)))
  expect_false(any(grepl("r-system-libs: bzip2 from", single, fixed = TRUE)))
  # Add bzip2 directly through the public helper. The package remembers both.
  use_r_system_deps("bzip2", path = pkg)
  expect_true(any(grepl("^bzip2-sys =", readLines(file.path(crate, "Cargo.toml")))))
  combined <- install("codec")
  expect_true(any(grepl("r-system-libs: bzip2 from", combined, fixed = TRUE)))
  flags <- readLines(rsp)
  expect_true(all(c('"-lz"', '"-lmxversion"') %in% flags))
  expect_true(any(endsWith(flags, 'private libs"')))
  timestamp <- file.mtime(rsp)
  install("codec")
  expect_identical(readLines(rsp), flags)
  expect_equal(file.mtime(rsp), timestamp)
  pkg_name <- basename(pkg)
  probe <- loadNamespace(pkg_name, lib.loc = lib)
  on.exit(unloadNamespace(pkg_name), add = TRUE)
  expect_equal(probe$checksum(), "cbf43926")
})
