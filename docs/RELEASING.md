# Installing miniextendr

Install the `miniextendr` R package to try the framework examples, or
install the command-line tool to work on an R package with Rust code.
To create a package from R, follow [Getting started](GETTING_STARTED.md)
for the separate `minirextendr` scaffolding package.

## Install the R package from GitHub

You need R 4.4 or newer, R's development tools, Cargo, Rust 1.88 or
newer and network access. The repository includes `configure`, so you
can install without Autoconf. In R, use `remotes` or `pak`.

```r
remotes::install_github("A2-ai/miniextendr", subdir = "rpkg")
# Alternatively, pak::pak("A2-ai/miniextendr/rpkg")
library(miniextendr)
```

To select a published tag, add `ref = "vX.Y.Z"` to the `remotes` call,
replacing `vX.Y.Z` with the tag name. For a build with the release's
exact Rust dependencies, choose the vendored tarball.

## Install a vendored release tarball

When a [GitHub release](https://github.com/A2-ai/miniextendr/releases)
includes a `miniextendr_X.Y.Z.tar.gz` asset, download that file. GitHub's
automatic source archives lack the bundled Rust dependencies.

You still need the same build tools and the R dependencies (`cli`,
`lifecycle`, `R6`, `S7` 1.0.0 or newer, and `vctrs`). With those installed,
you can build offline. Run this from the download directory, substituting
the actual file name.

```r
install.packages("miniextendr_X.Y.Z.tar.gz", repos = NULL, type = "source")
library(miniextendr)
```

## Install the CLI

With Cargo and Rust 1.88 or newer, install the current development version
from GitHub and check the installed binary.

```bash
cargo install --git https://github.com/A2-ai/miniextendr miniextendr-cli
miniextendr --version
```

To install a tagged version, replace `vX.Y.Z` with a published tag.

```bash
cargo install --git https://github.com/A2-ai/miniextendr --tag vX.Y.Z miniextendr-cli
```
