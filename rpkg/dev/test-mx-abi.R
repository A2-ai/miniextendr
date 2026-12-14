# Run from the repository root after installing rpkg. This separate R session
# keeps the consumer DLL mapped until all its finalizers have run.
test_mx_abi <- function() {
  loadNamespace("miniextendr")
  header <- system.file("include", "mx_abi.h", package = "miniextendr", mustWork = TRUE)
  build <- tempfile("mx-abi-")
  stopifnot(dir.create(build), file.copy(c("rpkg/dev/mx_abi_probe.c", header), build))
  previous <- setwd(build)
  on.exit(setwd(previous))

  status <- system2(file.path(R.home("bin"), "R"), c("CMD", "SHLIB", "mx_abi_probe.c"),
                    env = "PKG_CPPFLAGS=-I.")
  stopifnot(status == 0L)
  dll <- dyn.load(paste0("mx_abi_probe", .Platform$dynlib.ext))
  .Call("probe_mx_abi", PACKAGE = dll[["name"]])
  gc()
  stopifnot(identical(.Call("probe_mx_drops", PACKAGE = dll[["name"]]), 1L))
  message("Installed mx_abi.h passed wrap, get, query, method dispatch and finalization checks")
}

test_mx_abi()
