# Native ELF release experiment

This validation branch runs `elf-validation.yml` on native Ubuntu runners.
The workflow is scoped to the test branch. Package builds, scaffolds and the
ordinary CI path do not use this directory.

`matrix.py` supplies a temporary `R_MAKEVARS_USER` only to `R CMD INSTALL`.
The hook wraps the R shared library driver, not the Rust compiler. It keeps R's
objects, archive, additional libraries and flags, and varies the linker and
whether the generated version script and section collection are enabled.
`link.R` generates the candidate response from the archive alone. The extra
links, Python comparison code and test fixture tools are measuring instruments,
not proposed prerequisites for package authors.

For each package the job checks archive identity, the actual linker banner,
exact dynamic exports, and byte-identical fallback with tools missing after a
successful run. `map` is the median of three Rscript invocations. `link` lists
ordinary/localized medians across four pairs with alternating order.
`net-link` is the estimated added link-stage time (map plus localized minus
ordinary), not total install time. The reported install wall time includes
all replay links, inventory checks and Cargo work.

The install uses the BFD candidate. For each of the other variants, replace
only the library in a private copy of that installed package. Each probe runs
in a fresh R process. Never load two builds of a package into one R session.
Compare the ordinary and localized native tables and namespace exports, and
independently regenerate wrappers and wasm tables from the four DLLs. Run the
installed test suite on each localized variant.

- `full` builds the complete release fixture and exercises its installed C ABI.
- `vendor` packages `pigworld` with `miniextendr_build_tarball()`, verifies it
  contains the Cargo vendor tarball, and installs the tarball offline.
- `cross` builds producer and consumer, then exercises the installed header
  from C under all four ordinary/localized combinations per linker. Check the
  actual producer and consumer DLL paths, not just library search order.
