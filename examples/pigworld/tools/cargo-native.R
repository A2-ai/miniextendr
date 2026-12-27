# R package native providers and the bindings offered by the R scaffolder.
system_crates <- c(
  zlib = "libz-sys@1", bzip2 = "bzip2-sys@0.1", libdeflate = "libdeflate-sys@1",
  zstd = "zstd-sys@2", xz = "lzma-sys@0.1", pcre2 = "pcre2-sys@0.2",
  curl = "curl-sys@0.4", cairo = "cairo-sys-rs@0.21", pango = "pango-sys@0.21",
  png = "libpng-sys@1", tiff = "libtiff-sys@0.2", blas = "blas-sys@0.9",
  lapack = "lapack-sys@0.15"
)

system_features <- function(libraries) {
  if (!length(libraries)) return(character())
  unknown <- setdiff(libraries, c(names(system_crates), "all"))
  if (length(unknown))
    stop("Unknown R system libraries: ", paste(unknown, collapse = ", "),
         ". Choose from ", paste(c(names(system_crates), "all"), collapse = ", "), call. = FALSE)
  if ("all" %in% libraries) "r-system-libs" else paste0("r-system-", libraries)
}

package_features <- function(features) {
  field <- read.dcf("DESCRIPTION", fields = "Config/miniextendr/SystemLibs")[1L, 1L]
  libraries <- trimws(strsplit(field, ",", fixed = TRUE)[[1L]])
  paste(unique(c(strsplit(features, ",", fixed = TRUE)[[1L]], system_features(libraries))), collapse = ",")
}

# Inputs after each marker have already been tokenized by R's make recipe.
run <- function(command, args) {
  output <- suppressWarnings(system2(command, shQuote(args), stdout = TRUE))
  diagnostics <- grep('"reason":"compiler-message"', output, value = TRUE, fixed = TRUE)
  for (line in diagnostics) {
    rendered <- json_strings(line, "rendered")
    if (length(rendered) && !startsWith(rendered, "note: native-static-libs:") &&
        !startsWith(rendered, "note: link against the following native artifacts"))
      cat(rendered, file = stderr())
  }
  status <- attr(output, "status")
  if (length(status) && status != 0L)
    stop(command, " exited with status ", status, call. = FALSE)
  output
}

# Cargo emits compact serde_json. Read string tokens only, with R's string
# parser providing the JSON escape decoding. Never evaluate parsed input.
json_strings <- function(line, field, array = FALSE) {
  string <- '"(?:[^"\\\\]|\\\\.)*"'
  value <- if (array) paste0("\\[(?:", string, "(?:,", string, ")*)?\\]") else string
  match <- regmatches(line, regexec(paste0('"', field, '":(', value, ")"), line, perl = TRUE))[[1L]]
  if (!length(match)) return(character())
  tokens <- regmatches(match[2L], gregexpr(string, match[2L], perl = TRUE))[[1L]]
  vapply(tokens, function(s) as.character(parse(text = s, keep.source = FALSE)[[1L]]),
         "", USE.NAMES = FALSE)
}

quote_arg <- function(x) encodeString(x, quote = '"')

# GCC and clang response files, Cargo config strings and pkg-config path lists
# all accept forward slashes on Windows.
slashes <- function(x) chartr("\\", "/", x)

publish <- function(lines, path) {
  if (file.exists(path) && identical(readLines(path, warn = FALSE), lines)) return()
  tmp <- tempfile(tmpdir = dirname(path))
  on.exit(unlink(tmp))
  writeLines(lines, tmp, useBytes = TRUE)
  if (!file.rename(tmp, path)) stop("cannot publish ", path, call. = FALSE)
}

target_env <- function(key, target, host, fallback = "") {
  keys <- c(paste0(key, "_", target), paste0(key, "_", chartr("-", "_", target)),
            paste0(if (target == host) "HOST_" else "TARGET_", key), key)
  values <- Sys.getenv(keys, unset = NA_character_, names = FALSE)
  if (all(is.na(values))) fallback else values[which(!is.na(values))[1L]]
}

set_target_env <- function(key, target, value) {
  # The underscore spelling survives shells that discard non-identifiers.
  # Update an existing higher-priority dashed spelling as well.
  dashed <- paste0(key, "_", target)
  if (!is.na(Sys.getenv(dashed, unset = NA))) do.call(Sys.setenv, setNames(list(value), dashed))
  do.call(Sys.setenv, setNames(list(value), paste0(key, "_", chartr("-", "_", target))))
}

library_dirs <- function(flags) {
  indexes <- which(startsWith(flags, "-L"))
  dirs <- sub("^-L", "", flags[indexes])
  separate <- !nzchar(dirs)
  dirs[separate] <- flags[indexes[separate] + 1L]
  unique(dirs[!is.na(dirs) & nzchar(dirs)])
}

# Provide the same search roots to existing pkg-config/system-deps build
# scripts that R's compiler and linker see. A foreign target needs its own
# sysroot/pkg-config installation; never use the host's default .pc files.
pkg_environment <- function(target, host, soft, ldflags) {
  cross <- target != host
  dirs <- library_dirs(ldflags)
  dirs <- unique(c(dirs, if (nzchar(soft)) file.path(soft, "lib")))
  pcdirs <- file.path(dirs, "pkgconfig")
  relative <- !grepl("^(/|[A-Za-z]:)", slashes(pcdirs))
  pcdirs[relative] <- file.path("..", pcdirs[relative])
  pcdirs <- normalizePath(pcdirs[dir.exists(pcdirs)], winslash = "/")
  # Only enable cross probes with a target pkg-config, sysroot or isolated
  # libdir. In particular, do not append a host PKG_CONFIG_PATH to LOCAL_SOFT.
  isolate <- cross && !nzchar(target_env("PKG_CONFIG_SYSROOT_DIR", target, host)) &&
    !nzchar(target_env("PKG_CONFIG", target, host)) && !nzchar(target_env("PKG_CONFIG_LIBDIR", target, host))
  if (isolate) {
    if (!nzchar(soft)) return()
    pcdirs <- file.path(soft, c("lib/pkgconfig", "share/pkgconfig"))
    pcdirs <- normalizePath(pcdirs[dir.exists(pcdirs)], winslash = "/")
    if (!length(pcdirs)) return()
    set_target_env("PKG_CONFIG_LIBDIR", target, paste(pcdirs, collapse = .Platform$path.sep))
    set_target_env("PKG_CONFIG_PATH", target, "")
  }
  if (cross && nzchar(target_env("PKG_CONFIG_LIBDIR", target, host)) &&
      !nzchar(target_env("PKG_CONFIG_ALLOW_CROSS", target, host)))
    set_target_env("PKG_CONFIG_ALLOW_CROSS", target, "1")
  path <- target_env("PKG_CONFIG_PATH", target, host)
  paths <- c(if (nzchar(path)) path, pcdirs)
  if (length(paths)) set_target_env("PKG_CONFIG_PATH", target, paste(paths, collapse = .Platform$path.sep))
}

# The audited C backends below ship their Rust bindings. Their build scripts
# only locate/build the corresponding library and export header metadata.
# Use R's actual C driver to check both the header and a linked symbol, also
# on SDKs without a .pc file. Never run the target executable.
header_provider <- function(key, lib, header, expression, cc, cppflags, ldflags, target, dir, check = character()) {
  # R expands paths relative to the package's src directory.
  old <- setwd("..")
  on.exit(setwd(old))
  src <- file.path(dir, "probe.c")
  writeLines(c(paste0("#include <", header, ">"), check,
               paste0("int main(void) { return ", expression, "; }")), src)
  output <- file.path(dir, "headers")
  flags <- c(cc[-1L], cppflags)
  probe <- function(args, out)
    system2(cc[1L], shQuote(args), stdout = out, stderr = file.path(dir, "probe.log")) == 0L
  if (!probe(c(flags, src, ldflags, paste0("-l", lib), "-o", file.path(dir, "probe")), FALSE) ||
      !probe(c(flags, "-E", src), output)) {
    message("r-system-libs: R's compiler could not use ", header, " with -l", lib)
    return(character())
  }
  markers <- grep('^# [0-9]+ "', readLines(output, warn = FALSE), value = TRUE)
  headers <- slashes(sub('^# [0-9]+ "([^"]+)".*', "\\1", markers))
  inc <- dirname(headers[basename(headers) == header][1L])
  if (is.na(inc)) return(character())
  inc <- normalizePath(inc, winslash = "/")
  message("r-system-libs: ", key, " from ", inc, " (-l", lib, ")")
  dirs <- library_dirs(ldflags)
  c(paste0("[target.", quote_arg(target), ".", quote_arg(key), "]"),
    paste0('rustc-link-lib = [', quote_arg(lib), ']'),
    paste0('rustc-link-search = [', paste(quote_arg(if (length(dirs)) paste0("native=", normalizePath(dirs, winslash = "/", mustWork = FALSE)) else character()), collapse = ", "), ']'),
    paste0("include = ", quote_arg(inc)), paste0("root = ", quote_arg(dirname(inc))))
}

has_zstd_pc <- function(target, host, version) {
  pc <- target_env("PKG_CONFIG", target, host, "pkg-config")
  if (!nzchar(Sys.which(pc))) return(FALSE)
  keys <- c("PKG_CONFIG_PATH", "PKG_CONFIG_LIBDIR", "PKG_CONFIG_SYSROOT_DIR")
  old <- Sys.getenv(keys, unset = NA_character_)
  on.exit({
    Sys.unsetenv(names(old)[is.na(old)])
    if (any(!is.na(old))) do.call(Sys.setenv, as.list(old[!is.na(old)]))
  })
  values <- vapply(keys, target_env, "", target = target, host = host, fallback = NA_character_)
  if (any(!is.na(values))) do.call(Sys.setenv, as.list(values[!is.na(values)]))
  system2(pc, c("--atleast-version", version, "libzstd")) == 0L
}

native_response <- function(messages, target, mock, r_linalg = NULL, supplies_lapack = TRUE) {
  scripts <- grep('"reason":"build-script-executed"', messages, value = TRUE, fixed = TRUE)
  scripts <- Filter(function(line) {
    out <- json_strings(line, "out_dir")
    # Cargo versions differ below <profile>/build (name-hash or name/hash).
    profile <- sub("/build/[^/]+(/[^/]+)?/out$", "", slashes(out))
    length(out) == 1L && basename(dirname(profile)) == target
  }, scripts)
  id <- function(line) paste(json_strings(line, "package_id"), collapse = "")
  # Build scripts may finish in a different order on a parallel cold build.
  scripts <- scripts[order(vapply(scripts, id, ""))]
  replaced <- character()
  if (!is.null(r_linalg)) {
    # r-src queries R independently. Its FLIBS can even belong to a different
    # Fortran installation than the one the package's Makevars selected.
    artifacts <- grep('"name":"r_src"', messages, value = TRUE, fixed = TRUE)
    ids <- vapply(artifacts, id, "")
    provider <- vapply(scripts, id, "") %in% ids
    libraries <- unlist(lapply(scripts[provider], json_strings, "linked_libs", TRUE), use.names = FALSE)
    if (length(libraries)) replaced <- paste0("-l", sub("^dylib=", "", libraries))
    scripts <- scripts[!provider]
  }
  paths <- unlist(lapply(scripts, json_strings, "linked_paths", TRUE), use.names = FALSE)
  paths <- unique(paths)
  search <- character()
  for (p in paths) {
    if (grepl("^(dependency|crate)=", p)) next
    framework <- startsWith(p, "framework=")
    path <- sub("^(all|framework|native)=", "", p)
    search <- c(search, paste0(if (framework) "-F" else "-L", slashes(path)))
  }
  if (nzchar(mock)) search <- c(search, paste0("-L", slashes(mock)))
  # Only the root rustc receives --print. Cargo replays its diagnostic on a
  # fingerprint hit. The final archive already contains bundled static libs.
  notes <- grep('"message":"native-static-libs:', messages, fixed = TRUE, value = TRUE)
  if (length(notes) != 1L) stop("Cargo did not report the root staticlib's native libraries", call. = FALSE)
  line <- sub("^native-static-libs:", "", json_strings(notes, "message"))
  # R's driver supplies libR (some installations export it from R.bin) and
  # the macOS system runtime. R supplies its complete linear algebra link group.
  libs <- scan(text = line, what = "", quiet = TRUE)
  omit <- c("-lR", replaced, if (endsWith(target, "-apple-darwin")) "-lSystem",
            if (!is.null(r_linalg)) c("-lRblas", if (supplies_lapack) "-lRlapack", grep("^-l", r_linalg, value = TRUE)))
  keep <- !libs %in% omit
  r_frameworks <- r_linalg[which(r_linalg == "-framework") + 1L]
  pairs <- which(libs == "-framework")
  provided <- pairs[libs[pairs + 1L] %in% r_frameworks]
  keep[c(provided, provided + 1L)] <- FALSE
  c(quote_arg(search), quote_arg(libs[keep]))
}

main <- function(args) {
  target <- args[1L]
  soft <- args[2L]
  mock <- args[3L]
  settings <- c("CC", "CPPFLAGS", "CFLAGS", "LDFLAGS", "LAPACK_LIBS", "BLAS_LIBS", "FLIBS",
                "TCLTK_CPPFLAGS", "TCLTK_LIBS", "JAVA_CPPFLAGS", "JAVA_LIBS", "SHLIB_OPENMP_CFLAGS")
  keys <- c(settings, "cargo", "options", "rustc")
  markers <- match(paste0("--", keys), args)
  groups <- setNames(Map(function(a, b) args[seq_along(args) > a & seq_along(args) < b],
                         markers, c(markers[-1L], length(args) + 1L)), keys)
  # One argument per line, so a build.rs can consume these with str::lines()
  # without interpreting make variables or losing spaces in SDK paths.
  Sys.setenv(MINIEXTENDR_R_TARGET = target, MINIEXTENDR_R_SRC_DIR = normalizePath("..", winslash = "/"))
  for (key in settings)
    do.call(Sys.setenv, setNames(list(paste(groups[[key]], collapse = "\n")), paste0("MINIEXTENDR_R_", key)))
  cc <- groups$CC
  cppflags <- c(groups$CPPFLAGS, groups$CFLAGS)
  ldflags <- groups$LDFLAGS
  cargo <- groups$cargo[1L]
  toolchain <- groups$cargo[-1L]
  opts <- c(groups$options, "--target", target)
  rustc <- groups$rustc
  scratch <- tempfile("mx-native-")
  dir.create(scratch)
  on.exit(unlink(scratch, recursive = TRUE))
  host <- sub("^host: ", "", grep("^host: ", run(cargo, c(toolchain, "-vV")), value = TRUE))
  tree <- function(edges) {
    rows <- run(cargo, c(toolchain, "tree", opts, "--edges", edges,
                         "--prefix", "none", "--format", "{p}\t{f}"))
    sub(" [(][*][)]$", "", rows)
  }
  graph <- tree("normal,no-proc-macro")
  have <- function(crate, version) any(startsWith(graph, paste0(crate, " v", version)))
  enabled <- unlist(strsplit(sub("^--features=", "", grep("^--features=", opts, value = TRUE)),
                             ",", fixed = TRUE), use.names = FALSE)
  umbrella <- "r-system-libs" %in% enabled
  named <- sub("^r-system-", "", enabled[startsWith(enabled, "r-system-")])
  selected <- if (umbrella) names(system_crates) else named
  # On a native build a target.links override also matches host build tools.
  # Respect their implementation features even when the target requests stock C.
  audited <- intersect(selected, c("zlib", "bzip2", "libdeflate", "zstd"))
  crates <- sub("@.*", "", system_crates[audited])
  all <- if (target == host && any(sub(" .*", "", graph) %in% crates)) tree("normal,build") else graph
  features <- function(crate) {
    rows <- all[startsWith(all, paste0(crate, " v"))]
    unique(unlist(strsplit(sub("^.*\t", "", rows), ",", fixed = TRUE)))
  }
  config <- character()
  if (any(selected %in% c("zstd", "xz", "pcre2", "curl", "cairo", "pango", "png", "tiff")))
    pkg_environment(target, host, soft, ldflags)
  if ("zlib" %in% selected && have("libz-sys", "1.") && !any(c("static", "zlib-ng", "zlib-ng-no-cmake-experimental-community-maintained") %in% features("libz-sys")) &&
      Sys.getenv("LIBZ_SYS_STATIC") != "1")
    config <- header_provider("z", "z", "zlib.h", "zlibVersion()[0]", cc, cppflags, ldflags, target, scratch)
  if ("bzip2" %in% selected && have("bzip2-sys", "0.1.") && !any(c("static", "__disabled") %in% features("bzip2-sys")))
    config <- c(config, header_provider("bzip2", "bz2", "bzlib.h", "BZ2_bzlibVersion()[0]",
                                        cc, cppflags, ldflags, target, scratch))
  if ("libdeflate" %in% selected && have("libdeflate-sys", "1.") && !"freestanding" %in% features("libdeflate-sys"))
    config <- c(config, header_provider("libdeflate", "deflate", "libdeflate.h",
      "libdeflate_alloc_compressor(1) == 0", cc, cppflags, ldflags, target, scratch,
      c("#if LIBDEFLATE_VERSION_MAJOR != 1 || LIBDEFLATE_VERSION_MINOR < 23",
        "#error libdeflate 1.23 or later required", "#endif")))
  if ("zstd" %in% selected && have("zstd-sys", "2.") &&
      !any(c("experimental", "seekable", "vendored", "rust-backend", "non-cargo", "pkg-config",
             "zstdmt") %in% features("zstd-sys")) &&
      is.na(Sys.getenv("ZSTD_SYS_USE_PKG_CONFIG", unset = NA)) &&
      is.na(Sys.getenv("LIBZSTD_NO_PKG_CONFIG", unset = NA))) {
    row <- graph[startsWith(graph, "zstd-sys v")][1L]
    version <- sub("^.*[+]zstd[.]([0-9.]+).*", "\\1", row)
    if (grepl("^[0-9]+[.][0-9]+[.][0-9]+$", version)) {
      provider <- character()
      if (!"bindgen" %in% features("zstd-sys")) {
        parts <- as.integer(strsplit(version, ".", fixed = TRUE)[[1L]])
        minimum <- sum(parts * c(10000L, 100L, 1L))
        provider <- header_provider("zstd", "zstd", "zstd.h", "(int) ZSTD_versionNumber()",
          cc, cppflags, ldflags, target, scratch,
          c(sprintf("#if ZSTD_VERSION_NUMBER < %d", minimum), "#error incompatible zstd", "#endif"))
        if (length(provider) && (startsWith(target, "wasm") || endsWith(target, "-hermit")))
          provider <- c(provider, paste0("rustc-cfg = [", quote_arg('feature="std"'), "]"))
      }
      if (length(provider)) {
        config <- c(config, provider)
      } else if (target == host && has_zstd_pc(target, host, version)) {
        # The switch is process-wide. Set it only on a native build.
        Sys.setenv(ZSTD_SYS_USE_PKG_CONFIG = "1")
        message("r-system-libs: using libzstd from pkg-config")
      }
    }
  }
  opt <- character()
  if (length(config)) {
    path <- file.path(scratch, "providers.toml")
    writeLines(config, path)
    opt <- c("--config", path)
  }
  dash <- match("--", rustc)
  messages <- run(cargo, c(toolchain, "rustc", opt, opts, "--lib", "--message-format=json",
                           rustc[seq_len(dash)], "--print=native-static-libs", rustc[seq_along(rustc) > dash]))
  response <- normalizePath("../../rust-target", winslash = "/", mustWork = FALSE)
  dir.create(response, showWarnings = FALSE)
  make_linalg <- "blas-lapack" %in% enabled
  # blas-src/r and lapack-src/r both select r-src. Its build script only
  # emits individual -L/-l tokens and loses R's ordering and framework flags.
  from_r <- any(c("blas", "lapack") %in% selected) && have("r-src", "0.2.")
  lapack <- make_linalg || from_r || "lapack" %in% named || (umbrella && have("lapack-sys", ""))
  blas <- lapack || "blas" %in% named || (umbrella && have("blas-sys", ""))
  r_linalg <- if (blas) c(if (lapack) groups$LAPACK_LIBS, groups$BLAS_LIBS, groups$FLIBS)
  lines <- native_response(messages, target, mock, r_linalg, supplies_lapack = lapack)
  if (length(r_linalg) && !make_linalg) lines <- c(lines, quote_arg(r_linalg))
  publish(lines, file.path(response, "native-libs.rsp"))
}

if (sys.nframe() == 0L) {
  args <- commandArgs(TRUE)
  if (identical(args[1L], "--package-features")) cat(package_features(args[2L])) else main(args)
}
