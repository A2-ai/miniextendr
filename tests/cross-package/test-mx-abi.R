# Run from the repository root in a fresh R process, like rpkg/dev/test-mx-abi.R.
compile_probe <- function() {
  header <- system.file("include", "mx_abi.h", package = "producer.pkg", mustWork = TRUE)
  build <- tempfile("counter-probe-")
  stopifnot(dir.create(build), file.copy(c("tests/cross-package/counter_probe.c", header), build))
  previous <- setwd(build)
  on.exit(setwd(previous))
  status <- system2(file.path(R.home("bin"), "R"), c("CMD", "SHLIB", "counter_probe.c"),
                    env = "PKG_CPPFLAGS=-I.")
  stopifnot(status == 0L)
  dll <- dyn.load(paste0("counter_probe", .Platform$dynlib.ext))
  getNativeSymbolInfo("probe_counter", dll)
}

check_counter <- function(owner, step) {
  tag <- producer.pkg::debug_tag_counter()
  for (pkg in c("producer.pkg", "consumer.pkg")) {
    invoke <- function(method, arg = NULL, object = owner, id = tag) {
      .Call(probe, pkg, object, id, method, arg)
    }
    before <- producer.pkg::counter_get_value(owner)
    stopifnot(identical(invoke("value"), before),
              is.null(invoke("value", object = NULL)),
              is.null(invoke("value", id = strrep("0", 32L))))
    invoke("increment")
    stopifnot(identical(invoke("value"), before + step))
    invoke("add", 3L)
    # C gets the tagged result before a Rust view or R wrapper raises it.
    error <- invoke("add", "bad")
    stopifnot(inherits(error, "rust_condition_value"),
              isTRUE(attr(error, "__rust_condition__", exact = TRUE)),
              identical(error$kind, "conversion"),
              identical(producer.pkg::counter_get_value(owner), before + step + 3L))
  }
}

loadNamespace("producer.pkg")
loadNamespace("consumer.pkg")
probe <- compile_probe()
check_counter(producer.pkg::new_counter(40L), 1L)
check_counter(consumer.pkg::new_double_counter(80L), 2L)
message("C dispatch passed for both Rust Counter implementations through both DLLs")
