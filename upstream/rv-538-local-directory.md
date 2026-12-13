# rv add drops the directory of a local package

- **Upstream** [A2-ai/rv#538](https://github.com/A2-ai/rv/issues/538), opened 2026-11-19, remains open.
- **Our issue** [A2-ai/miniextendr#1556](https://github.com/A2-ai/miniextendr/issues/1556).
- **Impact** In rv 0.23.2-24248d9-1792413649, `rv add somedice --path . --directory rpkg --no-sync` writes only `name` and `path`. The repository root has no DESCRIPTION. Using `path = "rpkg"` alone loses the sibling Rust crate during the build.
- **Workaround** `minirextendr::use_rv()` writes `{ name = "somedice", path = ".", directory = "rpkg" }` directly in the dependency array. The rv resolver supports that form from 0.23.0.
- **Closes when** A released rv CLI preserves the directory and our supported versions all include that fix. Recheck a real sync before removing the workaround.
- **Last checked** 2026-12-13. Reproduced the omission with a scratch package and verified the explicit TOML by running `rv sync` and loading the installed package in a fresh R process. Its bootstrap script required the Cargo manifest above the package.
