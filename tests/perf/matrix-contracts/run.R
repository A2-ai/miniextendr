# From the repository root: Rscript tests/perf/matrix-contracts/run.R --with-mx
# Omit --with-mx to run the standalone C + Rust checks against another R.
invisible(compiler::enableJIT(0L))
src <- normalizePath("tests/perf/matrix-contracts")
with_mx <- "--with-mx" %in% commandArgs(trailingOnly = TRUE)
mx <- if (with_mx) asNamespace("miniextendr")
build <- tempfile("mx-matrix-contracts-")
stopifnot(dir.create(build), file.copy(file.path(src, "matrix_contracts.c"), build))
setwd(build)
run <- function(program, args) stopifnot(system2(program, args) == 0L)
run("rustc", c("--edition=2024", "--crate-type=staticlib", "-Dwarnings", "-O",
               shQuote(file.path(src, "fill.rs")), "-o", "libfill.a"))
Sys.setenv(PKG_LIBS = "libfill.a")
run(file.path(R.home("bin"), "R"), c("CMD", "SHLIB", "matrix_contracts.c"))
dll <- dyn.load(paste0("matrix_contracts", .Platform$dynlib.ext))
routine <- function(name) getNativeSymbolInfo(paste0("probe_", name), dll)
find <- routine("find")
find_row <- routine("find_row")
edit <- routine("edit")
patch <- routine("patch")
build_matrix <- routine("build")
same <- routine("same")
buffer <- routine("buffer")

compact <- function() structure(as.double(seq_len(8192L)), dim = c(4096L, 2L))
x <- compact()
stopifnot(!.Call(buffer, x),
          identical(.Call(find, x, 1L, 3, 1L), c(3, 3, 3)),
          identical(.Call(find, x, 1L, 3, 8L), c(3, 8, 1)),
          identical(.Call(find, x, 2L, 4097, 8L), c(1, 8, 1)),
          identical(.Call(find_row, x, 2L, 4098), 2L),
          identical(.Call(find_row, matrix(numeric(), 2L, 0L), 1L, 4), 0L),
          identical(.Call(find, matrix(numeric(), 0L, 1L), 1L, 3, 8L), c(0, 0, 0)),
          !.Call(buffer, x))
message("For the same match, block sizes 1 and 8 loaded 3 and 8 values in 3 and 1 requests.")

dimnames(x) <- list(NULL, c("first", "second"))
alias <- x
out <- .Call(edit, x, TRUE, FALSE)
stopifnot(.Call(same, .Call(edit, x, FALSE, FALSE), alias),
          !.Call(same, out, alias), !.Call(buffer, alias),
          identical(dimnames(out), dimnames(alias)), identical(dim(out), dim(alias)),
          identical(out[[1L]], -42), identical(alias[[1L]], 1),
          identical(out[[8192L]], 8192))
bad <- tryCatch(.Call(edit, x, TRUE, TRUE), error = identity)
stopifnot(identical(conditionMessage(bad), "abandoned private edit"),
          identical(alias[[1L]], 1), !.Call(buffer, alias))
bits <- matrix(c(1, NA_real_, NaN, -0, Inf), ncol = 1L)
names(bits) <- letters[1:5]
changed <- .Call(edit, bits, TRUE, FALSE)
stopifnot(identical(names(changed), names(bits)),
          identical(writeBin(as.vector(changed)[-1L], raw()), writeBin(as.vector(bits)[-1L], raw())))
for (other in list(structure(x, class = "calibrated"), structure(x, calibration = 12))) {
    stopifnot(.Call(same, .Call(edit, other, FALSE, FALSE), other),
              inherits(tryCatch(.Call(edit, other, TRUE, FALSE), error = identity), "error"))
}
message("Unchanged input kept identity. Detaching preserved shape, labels, and untouched bits. An abandoned edit left the alias compact.")

if (.Machine$sizeof.pointer == 8L) {
    limit <- mem.maxVSize()
    invisible(mem.maxVSize(min(limit, 512)))
    tryCatch({
        stopifnot(mem.maxVSize() <= 512)
        large <- structure(seq_len(3e9), dim = c(2L, 1500000000L))
        stopifnot(!.Call(buffer, large), .Call(same, .Call(edit, large, FALSE, FALSE), large),
                  identical(.Call(find, large, 1500000000L, 3e9, 2L), c(2, 2, 1)))
        patched <- .Call(patch, large, 3e9, -42)
        stopifnot(identical(dim(patched), dim(large)), !.Call(buffer, patched),
                  identical(patched[[3e9]], -42), identical(patched[[3e9 - 1]], 3e9 - 1),
                  identical(.Call(find, patched, 1500000000L, -42, 2L), c(2, 2, 2)),
                  !.Call(buffer, large), !.Call(buffer, patched))
        failure <- tryCatch(.Call(edit, large, TRUE, FALSE), error = identity)
        stopifnot(inherits(failure, "error"), !.Call(buffer, large), identical(large[[3e9]], 3e9))
    }, finally = mem.maxVSize(limit))
    message("A 512 MiB cap admitted selection, identity and a one-cell ALTREP patch. Full detachment failed and left the input usable.")
}

# Only the returned ALTREP retains its newly constructed base when gc() runs.
survivor <- .Call(patch, compact(), 2L, NA_real_)
invisible(gc())
stopifnot(identical(survivor[[2L]], NA_real_), identical(survivor[[8192L]], 8192),
          !.Call(buffer, survivor))

fill_tests <- function() {
    expected <- matrix(c(0, 1, 2, 100, 101, 102), nrow = 3L)
    stopifnot(identical(.Call(build_matrix, 3L, 2L, 0L), expected),
              identical(.Call(build_matrix, 0L, 3L, 2L), matrix(numeric(), 0L, 3L)),
              identical(.Call(build_matrix, 3L, 0L, 2L), matrix(numeric(), 3L, 0L)))
    for (mode in 1:2) {
        failure <- tryCatch(.Call(build_matrix, 3L, 2L, mode), error = identity)
        stopifnot(identical(conditionMessage(failure), sprintf("fill failed (code %d, joined 2)", mode)),
                  identical(.Call(build_matrix, 3L, 2L, 0L), expected))
    }
}
gctorture(TRUE)
tryCatch(fill_tests(), finally = gctorture(FALSE))
message("Both workers joined after a producer error and after the intentional Rust panic. Fresh construction succeeded after each failure.")

if (with_mx) {
    provider <- mx$rarray_region_matrix(FALSE, signal = TRUE)
    stopifnot(identical(.Call(find, provider, 2L, 6, 2L), c(2, 2, 1)),
              identical(.Call(find_row, provider, 5L, 9), 2L))
    masked <- .Call(patch, provider, 8, -42)
    stopifnot(identical(mx$rarray_matrix_column(masked, 2L), c(5, 6, -42, 8, 9)))
    later <- tryCatch(mx$rarray_matrix_column(provider, 2L), error = identity)
    stopifnot(inherits(later, "matrix_provider_error"), identical(later$offset, 7L),
              identical(mx$rarray_matrix_column(provider, 2L), c(5, 6, 7, 8, 9)))
    # The patch splits the first region after offset 5. The next block can
    # cover both the match at 6 and the condition at 7.
    ahead <- .Call(patch, mx$rarray_region_matrix(FALSE, TRUE), 6L, -1)
    stopifnot(identical(.Call(find, ahead, 2L, 6, 1L), c(2, 2, 2)))
    read_ahead_error <- tryCatch(.Call(find, ahead, 2L, 6, 2L), error = identity)
    stopifnot(inherits(read_ahead_error, "matrix_provider_error"),
              identical(read_ahead_error$offset, 7L))
    old_edit <- mx$zero_copy_rcow_f64_mutated_is_copy(x)
    stopifnot(is.null(dim(old_edit)), identical(old_edit[[1L]], 2))
    message("The draft provider still signalled at offset 7 on the later full read. The existing RCow edit returned a vector without dimensions.")
}
cat(R.version.string, "\n")
