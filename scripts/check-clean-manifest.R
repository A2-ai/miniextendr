# Use the same vendor path checks as miniextendr_doctor() before just clean.
source("minirextendr/R/doctor.R")
source("minirextendr/R/clean-vendor-leak.R")

if (length(frozen_manifest_entries("rpkg"))) {
  repair <- if (file.exists(prefreeze_sidecar_path("rpkg"))) {
    "Run just clean-vendor-leak to restore the pre-freeze snapshot."
  } else {
    "Restore the original dependency paths in rpkg/src/rust/Cargo.toml from before freezing."
  }
  stop("rpkg/src/rust/Cargo.toml has vendor-bound dependencies. ", repair, call. = FALSE)
}
