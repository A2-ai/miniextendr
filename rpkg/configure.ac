AC_INIT([miniextendr], [0.1.0])

dnl Use tools/ directory for auxiliary build files (config.guess, config.sub)
dnl This avoids the CRAN NOTE about non-standard top-level files
AC_CONFIG_AUX_DIR([tools])

dnl Verify we're running from the R package directory (not the monorepo root)
dnl This prevents accidental creation of src/, config.log, etc. in the wrong place
dnl Branch the diagnostic so it names the file that is actually missing.
if test ! -f "DESCRIPTION"; then
  AC_MSG_ERROR([configure must be run from the rpkg directory (where DESCRIPTION exists).

  If you're in the monorepo root, run:
    cd rpkg && ./configure
  Or use:
    just configure])
fi
if test ! -f "NAMESPACE"; then
  AC_MSG_ERROR([NAMESPACE not found (DESCRIPTION is present, so the working directory is correct).

  Generate it before configuring:
    Rscript -e 'devtools::document()'
  Or add a stub NAMESPACE if you have no roxygen tags yet.])
fi

dnl Canonicalize build/host triples for cross-compilation support
AC_CANONICAL_HOST

dnl Ensure R_HOME is set and valid
if test -z "$R_HOME"; then
  R_HOME="$(R RHOME 2>/dev/null)"
  if test $? -ne 0 || test -z "$R_HOME"; then
    AC_MSG_ERROR([R not found. Please ensure R is installed and on PATH, or set R_HOME.])
  fi
fi
if test ! -d "$R_HOME"; then
  AC_MSG_ERROR([R_HOME directory does not exist: $R_HOME])
fi

dnl ---- canonical paths ----
abs_top_srcdir="$(cd "$srcdir" && pwd)"
AC_SUBST([ABS_TOP_SRCDIR], ["$abs_top_srcdir"])
abs_rpkg_src="$abs_top_srcdir/src"
AC_SUBST([ABS_RPKG_SRCDIR], ["$abs_rpkg_src"])
RUST_SRC_DIR="$abs_rpkg_src/rust"

dnl ---- source-tree classification ----
dnl Configure never creates inst/vendor.tar.xz. It only consumes that explicit
dnl install-mode signal. Vendoring belongs to the explicit tarball workflow
dnl (`just vendor`, miniextendr_vendor(), miniextendr_build_tarball()).
dnl SOURCE_IS_GIT exists solely for the leaked-tarball guard; SOURCE_IS_BUILT
dnl also gates the post-link cleanup in src/Makevars.in.
SOURCE_IS_GIT=false
_walk_dir="$abs_top_srcdir"
dnl Rtools dirname returns the drive itself at the root (e.g. D:).
while test -n "$_walk_dir" && test "$_walk_dir" != "/"; do
  if test -e "$_walk_dir/.git"; then
    SOURCE_IS_GIT=true
    break
  fi
  _parent_dir=$(dirname "$_walk_dir")
  test "$_walk_dir" != "$_parent_dir" || break
  _walk_dir=$_parent_dir
done

dnl Distinguish a checked-out source tree from a package produced by
dnl 'R CMD build' / installed by 'R CMD INSTALL'. R stamps a 'Packaged:' field
dnl into the DESCRIPTION it seals (tools:::.build_packages, unconditional) and
dnl 'R CMD INSTALL' adds 'Built:'. A git working tree's DESCRIPTION has neither.
dnl Used by the leaked-tarball guard below to avoid misfiring on a legitimate
dnl built-tarball install that happens to be extracted into a dir nested under
dnl the repo .git (e.g. <pkg>.Rcheck/<pkg>/ during 'R CMD check').
dnl src/Makevars.in reads it too: a built package is a throwaway unpack, so its
dnl install removes the package-local target directories after the link, as a
dnl vendored install does. From R 4.5 the symbol-table pass of 'R CMD INSTALL'
dnl (run when 'R CMD check' sets _R_SHLIB_BUILD_OBJECTS_SYMBOL_TABLES_) also
dnl reads a static library named in PKG_LIBS that is still inside the package,
dnl and the compiled-code check then attributes libc's exit, abort and _exit
dnl from Rust's std to the package (A2-ai/miniextendr#1795).
SOURCE_IS_BUILT=false
if grep -Eq '^(Packaged|Built):' "$abs_top_srcdir/DESCRIPTION" 2>/dev/null; then
  SOURCE_IS_BUILT=true
fi
AC_SUBST([SOURCE_IS_BUILT])

dnl ---- leaked-tarball guard (A2-ai/miniextendr#1029) ----
dnl A vendor tarball sitting in a git-tracked source tree is almost always a
dnl LEAK: a previous 'just r-cmd-build' / 'r-cmd-check' / 'devtools-build'
dnl produced inst/vendor.tar.xz and the trap-clean was bypassed (SIGKILL, a
dnl crashed shell, a manual 'cargo revendor' left behind, etc.). The 'just'
dnl consume-recipes (rcmdinstall, devtools-test/-load/-install) catch this via
dnl '_assert-no-vendor-leak', and miniextendr_doctor() reports it — but a bare
dnl 'R CMD INSTALL rpkg/' (or 'bash ./configure') straight from the shell has no
dnl such guard. configure would silently flip to tarball mode, build against the
dnl frozen vendored sources, and ignore every local workspace edit. Fail loud
dnl instead, pointing at the same remediation the 'just' guards use.
dnl
dnl Three conditions must all hold for this to be a genuine leak:
dnl   1. inst/vendor.tar.xz is present (otherwise nothing flips tarball mode).
dnl   2. SOURCE_IS_GIT=true — there is a .git ancestor.
dnl   3. SOURCE_IS_BUILT=false — DESCRIPTION has no 'Packaged:'/'Built:' field,
dnl      i.e. this is a real git working tree, NOT a package produced by
dnl      'R CMD build'. This is the load-bearing discriminator: 'R CMD build'
dnl      stamps a 'Packaged:' line into the sealed DESCRIPTION (R's
dnl      tools:::.build_packages writes it unconditionally), and 'R CMD INSTALL'
dnl      adds 'Built:'. So an extracted/built package always carries one of
dnl      those fields, while a checked-out source tree never does.
dnl
dnl Why this does NOT break the legitimate produce-then-consume paths:
dnl   * 'just r-cmd-check' builds a tarball (DESCRIPTION gains 'Packaged:'), then
dnl     'R CMD check' EXTRACTS it into <pkg>.Rcheck/<pkg>/ — which, because the
dnl     check dir lives inside the repo working tree, is nested UNDER the repo's
dnl     .git (SOURCE_IS_GIT=true) AND ships the bundled inst/vendor.tar.xz
dnl     (intentional tarball mode). Before the SOURCE_IS_BUILT gate this misfired
dnl     and aborted every CI R CMD check. The 'Packaged:' field suppresses it:
dnl     this is a legitimate built-tarball install, not a source-tree leak. Same
dnl     for CRAN's 'R CMD check' and any end-user tarball install.
if test -f "$abs_top_srcdir/inst/vendor.tar.xz" \
   && test "$SOURCE_IS_GIT" = "true" \
   && test "$SOURCE_IS_BUILT" = "false"; then
  AC_MSG_ERROR([leaked vendor tarball detected in a git-tracked source tree.

  inst/vendor.tar.xz is present AND this is a git working tree, so configure
  would silently enter tarball mode and build against frozen vendored sources,
  ignoring any local workspace edits. This is almost always a leftover from an
  interrupted 'just r-cmd-build', 'just r-cmd-check', or 'just devtools-build'.

  In this repository, run:
    just clean-vendor-leak

  Recover with, in R:
    minirextendr::miniextendr_clean_vendor_leak("$abs_top_srcdir")
  It removes the archive and, if vendoring rewrote src/rust/Cargo.toml
  (cargo revendor --freeze), restores it from src/rust/.Cargo.toml.prefreeze.
  src/rust/Cargo.lock is left as is: cargo re-resolves it on the next
  build from source (or restore it with git). Without a snapshot, restore the
  original dependency paths and patch entries by hand (git diff).

  Removing inst/vendor.tar.xz alone does not repair a frozen manifest.
  minirextendr::miniextendr_doctor("$abs_top_srcdir") reports both.

  See CLAUDE.md section 'The install-mode latch' and issue 1029.])
fi

dnl ---- install-mode detection ----
dnl Single signal: presence of inst/vendor.tar.xz, produced only by the explicit
dnl tarball workflow (`just vendor`, miniextendr_vendor()).
dnl   Tarball install (R CMD INSTALL <built-tarball>): tarball is in the
dnl     artifact. configure unpacks it, writes a vendored cargo source
dnl     replacement, and builds offline.
dnl   Source install (R CMD INSTALL ., devtools::install, install_github, etc.):
dnl     no tarball. configure leaves vendoring alone and lets cargo resolve deps
dnl     over the network
dnl     (or via monorepo path overrides — see below).
dnl
dnl See https://a2-ai.github.io/miniextendr/manual/cran-compatibility/ for the full decision table.
if test -f "$abs_top_srcdir/inst/vendor.tar.xz"; then
  IS_TARBALL_INSTALL=true
  _install_mode_label="tarball install (offline, vendored)"
else
  IS_TARBALL_INSTALL=false
  _install_mode_label="source install (cargo network)"
fi
AC_SUBST([IS_TARBALL_INSTALL])
AC_MSG_NOTICE([install mode         = $_install_mode_label])

dnl In tarball mode cargo must run --offline so the build cannot accidentally
dnl reach for crates.io. In source mode we leave cargo's default resolution.
if test "$IS_TARBALL_INSTALL" = "true"; then
  CARGO_OFFLINE_FLAG="--offline"
else
  CARGO_OFFLINE_FLAG=""
fi
AC_SUBST([CARGO_OFFLINE_FLAG])

dnl Set cargo features flag
dnl
dnl rpkg is a demo package that demonstrates ALL miniextendr features.
dnl Enable all optional features by default. Advanced users can override
dnl via the CARGO_FEATURES environment variable.
dnl
dnl Note: 'nonapi' feature causes R CMD check warnings/errors (non-API calls).
dnl Only enable when you specifically need those features and understand the risks.
AC_ARG_VAR([CARGO_FEATURES], [Comma-separated cargo features to enable (e.g., "nonapi,rayon")])

dnl A release tarball builds with the features recorded in tools/cargo-features,
dnl the ones its R wrappers, NAMESPACE and man/ were generated with
dnl (tools/write-wrappers.R writes the file in every other install).
dnl detect-features.R on this machine could decide otherwise and compile other
dnl #[miniextendr] items than the tarball documents. An empty record means no
dnl features: setting CARGO_FEATURES, even to "", skips the detection below.
dnl CARGO_FEATURES still overrides the record; write-wrappers.R stops the
dnl install when that changes the wrappers.
if test -z "${CARGO_FEATURES+x}" && test "$IS_TARBALL_INSTALL" = "true" \
   && test -f "${srcdir}/tools/cargo-features"; then
  CARGO_FEATURES=$(sed '/^#/d' "${srcdir}/tools/cargo-features" | tr -d ' \r\n')
  AC_MSG_NOTICE([Cargo features recorded in the tarball: ${CARGO_FEATURES:-none}])
fi

if test -z "${CARGO_FEATURES+x}"; then
  if test -f "${srcdir}/tools/detect-features.R"; then
    CARGO_FEATURES=$("${R_HOME}/bin/Rscript" "${srcdir}/tools/detect-features.R" 2>/dev/null || echo "")
    if test -n "$CARGO_FEATURES"; then
      AC_MSG_NOTICE([Auto-detected features: $CARGO_FEATURES])
    fi
  fi
  if test -z "$CARGO_FEATURES"; then
    dnl Fallback list (used when tools/detect-features.R is absent or errors).
    dnl Kept in sync with what detect-features.R enables on a fully-equipped
    dnl machine: every optional integration feature, plus connections and jiff.
    dnl Excludes meta/aggregate (default, full), risky (nonapi), dev/diagnostic
    dnl (macro-coverage, growth-debug), the #[miniextendr] option defaults
    dnl (strict-default, coerce-default), the class-system selectors
    dnl (r6-default, s7-default), and indicatif.
    CARGO_FEATURES="rayon,rand,rand_distr,either,ndarray,nalgebra,serde,serde_json,num-bigint,num-rational,rust_decimal,ordered-float,uuid,regex,indexmap,time,jiff,num-traits,bytes,num-complex,url,sha2,bitflags,bitvec,aho-corasick,toml,tabled,tinyvec,raw_conversions,vctrs,borsh,arrow,datafusion,log,connections,blake3,md5,globset,zstd,blas-lapack"
  fi
fi

dnl Package authors select providers once with minirextendr::use_r_system_deps().
dnl The selection also applies to release tarballs and explicit feature lists.
if grep -q '^Config/miniextendr/SystemLibs:' "${srcdir}/DESCRIPTION"; then
  CARGO_FEATURES=$("${R_HOME}/bin/Rscript" --vanilla "${srcdir}/tools/cargo-native.R" --package-features "$CARGO_FEATURES") ||
    AC_MSG_ERROR([invalid Config/miniextendr/SystemLibs in DESCRIPTION])
fi

if test -n "$CARGO_FEATURES"; then
  CARGO_FEATURES_FLAG="--features=$CARGO_FEATURES"
else
  CARGO_FEATURES_FLAG=""
fi
AC_SUBST([CARGO_FEATURES_FLAG])

dnl ---- R's BLAS/LAPACK (the package's `blas-lapack` feature) ----
dnl miniextendr-api's `blas-lapack` feature declares R's own dgemm_/dgesv_.
dnl A staticlib carries no link directives, so the package links R's
dnl libraries itself, as Writing R Extensions prescribes for BLAS/LAPACK
dnl callers. The value is literal make syntax: make expands the three
dnl variables from R's Makeconf (or an R_MAKEVARS_USER override, such as the
dnl webR build's) when it links. Keyed on the package's own feature name in
dnl CARGO_FEATURES: enabling miniextendr-api/blas-lapack only on the
dnl dependency line bypasses this, so packages forward a feature of their own.
case ",$CARGO_FEATURES," in
  *,blas-lapack,*) BLAS_LAPACK_PKG_LIBS='$(LAPACK_LIBS) $(BLAS_LIBS) $(FLIBS)' ;;
  *)               BLAS_LAPACK_PKG_LIBS="" ;;
esac
AC_SUBST([BLAS_LAPACK_PKG_LIBS])

dnl ---- tool discovery ----
AC_PATH_TOOL([CARGO],[cargo],[no])
AC_PATH_TOOL([RUSTC],[rustc],[no])
AC_PATH_PROG([SED],[sed],[no])
AC_PATH_PROG([CYGPATH],[cygpath],[no])
AS_IF([test "x$CARGO" = "xno"], [AC_MSG_ERROR([`cargo` not found])])
AS_IF([test "x$RUSTC" = "xno"], [AC_MSG_ERROR([`rustc` not found])])
AS_IF([test "x$SED" = "xno"], [AC_MSG_ERROR([`sed` not found])])
AC_SUBST([CARGO])

dnl Use native paths for Cargo on Windows/MSYS to avoid path mangling.
abs_rpkg_src_cargo="$abs_rpkg_src"
abs_top_srcdir_cargo="$abs_top_srcdir"
case "$host_os" in
  *msys*|*cygwin*|*mingw*)
    if test "x$CYGPATH" != "xno"; then
      abs_rpkg_src_cargo="$($CYGPATH -m "$abs_rpkg_src")"
      abs_top_srcdir_cargo="$($CYGPATH -m "$abs_top_srcdir")"
    fi
    ;;
esac
AC_SUBST([ABS_RPKG_SRC_CARGO], ["$abs_rpkg_src_cargo"])

dnl Report rustc version (required by CRAN for Rust packages)
RUSTC_VERSION="$($RUSTC --version)"
AC_MSG_NOTICE([using $RUSTC_VERSION])

dnl Check minimum rustc version (miniextendr needs rustc 1.88+: edition 2024 and let-chains)
RUSTC_VERSION_NUM=`echo "$RUSTC_VERSION" | "$SED" 's/rustc \(@<:@0-9@:>@*\.@<:@0-9@:>@*\.@<:@0-9@:>@*\).*/\1/'`
RUSTC_MAJOR=`echo "$RUSTC_VERSION_NUM" | cut -d. -f1`
RUSTC_MINOR=`echo "$RUSTC_VERSION_NUM" | cut -d. -f2`
MIN_RUSTC_MAJOR=1
MIN_RUSTC_MINOR=88
if test "$RUSTC_MAJOR" -lt "$MIN_RUSTC_MAJOR" || \
   (test "$RUSTC_MAJOR" -eq "$MIN_RUSTC_MAJOR" && test "$RUSTC_MINOR" -lt "$MIN_RUSTC_MINOR"); then
  AC_MSG_ERROR([rustc $MIN_RUSTC_MAJOR.$MIN_RUSTC_MINOR+ required by miniextendr, found $RUSTC_VERSION_NUM])
fi

dnl ---- path dependencies outside the package ----
dnl A path dependency outside the package directory is not source-replaceable:
dnl bootstrap.R stages it under src/rust/vendor while the package still sits in
dnl its repository. An installer that takes the package directory out without
dnl running bootstrap.R (older rv releases, a plain R CMD build of the package
dnl directory) strands it, and cargo would fail later with an opaque manifest
dnl error. The check stops here naming the missing path and the installs that
dnl work, or, when this build directory is a tree of symlinks into the package,
dnl stages the dependencies from there into this tree. Tarball mode is
dnl vendored, so it is skipped.
if test "$IS_TARBALL_INSTALL" != "true"; then
  test -f "${srcdir}/tools/dev-bootstrap.R" || \
    AC_MSG_ERROR([tools/dev-bootstrap.R not found. It ships with the package template; restore it, e.g. with minirextendr::upgrade_miniextendr_package().])
  "${R_HOME}/bin/Rscript" "${srcdir}/tools/dev-bootstrap.R" configure || \
    AC_MSG_ERROR([a path dependency outside the package is missing; see the message above])
fi

dnl Allow explicit toolchain (e.g. +nightly); default empty (use default toolchain)
AC_ARG_VAR([RUST_TOOLCHAIN],[Rust toolchain selector like '+stable' or '+nightly'])
: ${RUST_TOOLCHAIN=""}
AC_SUBST([RUST_TOOLCHAIN])

dnl ---- wasm32 / webR install detection ----
dnl When R CMD INSTALL passes CC=emcc (webR's Makevars injects this), we're
dnl cross-compiling for wasm32. Override the Cargo target, force nightly only
dnl if the user hasn't pinned RUST_TOOLCHAIN, and validate that the
dnl pre-generated wasm_registry.rs is present.
AC_MSG_CHECKING([whether CC is emscripten (webR/wasm32 install)])
case "${CC}" in
  *emcc*|*em++*)
    is_wasm_install=true
    CARGO_BUILD_TARGET=wasm32-unknown-emscripten
    if test -z "$RUST_TOOLCHAIN"; then
      RUST_TOOLCHAIN="+nightly"
    fi
    CARGO_BUILD_STD_FLAG="-Z build-std=std,panic_abort"
    AC_MSG_RESULT([yes])
    ;;
  *)
    is_wasm_install=false
    CARGO_BUILD_STD_FLAG=
    AC_MSG_RESULT([no])
    ;;
esac
if test "$is_wasm_install" = true; then
  if test ! -f "$srcdir/src/rust/wasm_registry.rs"; then
    AC_MSG_ERROR([wasm32 install requires src/rust/wasm_registry.rs.
Run 'R CMD INSTALL' (or 'just rcmdinstall') on the host first to regenerate
it from the linkme slice contents, then ship the source tree to the wasm builder.])
  fi
fi
AC_SUBST([IS_WASM_INSTALL], [$is_wasm_install])
AC_SUBST([CARGO_BUILD_STD_FLAG])
dnl CARGO_BUILD_TARGET is AC_SUBST'd later in the Cargo target/profile section.

CARGO_CMD="$CARGO $RUST_TOOLCHAIN"

dnl ---- Cargo target/profile configuration ----
AC_ARG_VAR([CARGO_TARGET_DIR], [Cargo target directory (default: rust-target, outside src/)])
CARGO_TARGET_DIR_USER_SET=false
if test -n "$CARGO_TARGET_DIR"; then
  CARGO_TARGET_DIR_USER_SET=true
  mkdir -p "$CARGO_TARGET_DIR" || AC_MSG_ERROR([Cannot create CARGO_TARGET_DIR])
  CARGO_TARGET_DIR="$(cd "$CARGO_TARGET_DIR" && pwd)"
else
  CARGO_TARGET_DIR="$abs_top_srcdir/rust-target"
fi
AC_SUBST([CARGO_TARGET_DIR_USER_SET])
AC_SUBST([CARGO_TARGET_DIR])

CARGO_TARGET_DIR_CARGO="$CARGO_TARGET_DIR"
if test "x$CYGPATH" != "xno"; then
  CARGO_TARGET_DIR_CARGO="$($CYGPATH -m "$CARGO_TARGET_DIR")"
fi
AC_SUBST([CARGO_TARGET_DIR_CARGO])

AC_ARG_VAR([CARGO_PROFILE], [Cargo build profile (dev or release)])
: ${CARGO_PROFILE="release"}
if test "$CARGO_PROFILE" = "debug"; then
  AC_MSG_WARN([CARGO_PROFILE=debug is invalid for cargo; using 'dev' instead])
  CARGO_PROFILE="dev"
fi
AC_SUBST([CARGO_PROFILE])

if test "$CARGO_PROFILE" = "dev"; then
  CARGO_PROFILE_DIR="debug"
else
  CARGO_PROFILE_DIR="$CARGO_PROFILE"
fi

AC_ARG_VAR([ENV_RUSTFLAGS], [Rust compiler flags passed as RUSTFLAGS])
: ${ENV_RUSTFLAGS="$RUSTFLAGS"}
dnl wasm32/webR side-modules need one RUSTFLAGS adjustment. See A2-ai/miniextendr#494.
dnl
dnl -Zdefault-visibility=hidden
dnl    Without it, the Rust staticlib drags roughly 3000 mangled stdlib/dep symbols
dnl    into the side-module's EXPORT table. webR's JS-side dyn.load then fails
dnl    ('TypeError: Cannot read properties of undefined' on the pinned emcc; a
dnl    hard 'emcc: error: invalid export name' on emcc 4.0.8+). Hiding all
dnl    symbols by default leaves only our '#[no_mangle] extern "C"' entry
dnl    points exported, so the default SIDE_MODULE=1 export set stays tiny.
dnl    This is savvy's approach (yutannihilation/savvy#372), endorsed by
dnl    webR's maintainer (r-wasm/webr#532). It is a nightly -Z flag, but the
dnl    wasm target already mandates nightly via -Z build-std, so it adds no
dnl    new constraint.
dnl
dnl '-C relocation-model=pic' used to be set here too but was dropped (A2-ai/miniextendr#745):
dnl PR A2-ai/miniextendr#749 proved the emcc side-module link succeeds without it, and tier-3
dnl (A2-ai/miniextendr#492) confirms the module still loads at runtime. wasm32-unknown-emscripten
dnl is position-independent by default, so the explicit flag was a no-op. Do not
dnl re-add without re-running the A2-ai/miniextendr#749 experiment.
if test "$is_wasm_install" = true; then
  ENV_RUSTFLAGS="$ENV_RUSTFLAGS -Zdefault-visibility=hidden"
fi
AC_SUBST([ENV_RUSTFLAGS])

AC_ARG_VAR([CARGO_HOME], [cargo registry/cache directory (defaults to ~/.cargo; \
  useful in restricted environments where HOME is read-only)])
: ${CARGO_HOME=""}
AC_SUBST([CARGO_HOME])
AS_IF([test -n "$CARGO_HOME"], [AC_MSG_NOTICE([CARGO_HOME           = $CARGO_HOME])])

AC_ARG_VAR([CARGO_BUILD_TARGET], [Cargo build target triple (e.g. aarch64-apple-darwin)])
if test -z "$CARGO_BUILD_TARGET"; then
  if test -n "$host" && test -n "$build" && test "$host" != "$build"; then
    CARGO_BUILD_TARGET="$host"
    AC_MSG_NOTICE([CARGO_BUILD_TARGET not set; using host triple $host])
    AC_MSG_WARN([Autoconf host triple '$host' may differ from Rust target triple.
  If the build fails, set CARGO_BUILD_TARGET explicitly (e.g. x86_64-unknown-linux-gnu).
  Run 'rustc --print target-list' to see valid Rust targets.])
  else
    CARGO_BUILD_TARGET=""
    dnl Windows: R is built with Rtools' MinGW toolchain, so the Rust staticlib
    dnl must be a *-pc-windows-gnu one. Without a pin cargo builds for rustup's
    dnl default host, usually *-pc-windows-msvc, which the MinGW link cannot use.
    case "$host_os" in
      *msys*|*cygwin*|*mingw*)
        case "$host_cpu" in
          aarch64*)       CARGO_BUILD_TARGET="aarch64-pc-windows-gnu" ;;
          x86_64*|amd64*) CARGO_BUILD_TARGET="x86_64-pc-windows-gnu" ;;
        esac
        AS_IF([test -n "$CARGO_BUILD_TARGET"],
          [AC_MSG_NOTICE([CARGO_BUILD_TARGET not set; using $CARGO_BUILD_TARGET for the MinGW toolchain (needs: rustup target add $CARGO_BUILD_TARGET)])])
        ;;
    esac
  fi
fi
dnl The explicit target separates target build-script outputs from host-only
dnl tools even for native builds. Make expands R's compiler and linker flags.
NATIVE_LINK_ARG=
NATIVE_LINK_DEP=
case ",$CARGO_FEATURES," in
  *,r-system-*,*)
    if test -z "$CARGO_BUILD_TARGET"; then
      CARGO_BUILD_TARGET=$("$RUSTC" $RUST_TOOLCHAIN -vV | sed -n 's/^host: //p')
      test -n "$CARGO_BUILD_TARGET" || AC_MSG_ERROR([cannot determine the Rust target])
    fi
    NATIVE_LINK_DEP='../rust-target/native-libs.rsp'
    NATIVE_LINK_ARG="@$NATIVE_LINK_DEP"
    ;;
esac
AC_SUBST([NATIVE_LINK_ARG])
AC_SUBST([NATIVE_LINK_DEP])
AC_SUBST([CARGO_BUILD_TARGET])

if test -n "$CARGO_BUILD_TARGET"; then
  CARGO_LIBDIR="$CARGO_TARGET_DIR/$CARGO_BUILD_TARGET/$CARGO_PROFILE_DIR"
else
  CARGO_LIBDIR="$CARGO_TARGET_DIR/$CARGO_PROFILE_DIR"
fi
AC_SUBST([CARGO_LIBDIR])

AC_MSG_NOTICE([R_HOME               = $R_HOME])
AC_MSG_NOTICE([CARGO_TARGET_DIR     = $CARGO_TARGET_DIR])
AC_MSG_NOTICE([CARGO_PROFILE        = $CARGO_PROFILE])
AC_MSG_NOTICE([ENV_RUSTFLAGS        = $ENV_RUSTFLAGS])
AC_MSG_NOTICE([CARGO_LIBDIR         = $CARGO_LIBDIR])
AS_IF([test -n "$RUST_TOOLCHAIN"],     [AC_MSG_NOTICE([RUST_TOOLCHAIN       = $RUST_TOOLCHAIN])])
AS_IF([test -n "$CARGO_BUILD_TARGET"], [AC_MSG_NOTICE([CARGO_BUILD_TARGET   = $CARGO_BUILD_TARGET])])
AS_IF([test -n "$CARGO_FEATURES"],     [AC_MSG_NOTICE([CARGO_FEATURES       = $CARGO_FEATURES])])
AS_IF([test -n "$BLAS_LAPACK_PKG_LIBS"], [AC_MSG_NOTICE([BLAS_LAPACK_PKG_LIBS = $BLAS_LAPACK_PKG_LIBS])])
AS_IF([test "$IS_WASM_INSTALL" = "true"],  [AC_MSG_NOTICE([IS_WASM_INSTALL      = true (CC=emcc detected)])])
AS_IF([test -n "$CARGO_BUILD_STD_FLAG"],   [AC_MSG_NOTICE([CARGO_BUILD_STD_FLAG = $CARGO_BUILD_STD_FLAG])])

dnl ---- package name → Rust-safe variants ----
CARGO_STATICLIB_NAME="$(echo "$PACKAGE_NAME" | $SED 's/-/_/g; s/\./_/g')"
AC_SUBST([CARGO_STATICLIB_NAME])
AC_MSG_NOTICE([CARGO_STATICLIB_NAME = $CARGO_STATICLIB_NAME])

dnl ---- Native R package include paths (for bindgen C shim compilation) ----
NATIVE_PKG_CPPFLAGS=""

CLI_INCLUDE=$("${R_HOME}/bin/Rscript" -e "cat(system.file('include', package='cli'))")
if test -n "$CLI_INCLUDE" && test -d "$CLI_INCLUDE"; then
  NATIVE_PKG_CPPFLAGS="$NATIVE_PKG_CPPFLAGS -I$CLI_INCLUDE"
  AC_MSG_NOTICE([cli include: $CLI_INCLUDE])
else
  AC_MSG_WARN([cli package not found — native CLI bindings will not compile])
fi
AC_SUBST([NATIVE_PKG_CPPFLAGS])

AC_CONFIG_SRCDIR([src/rust/lib.rs])

dnl ---- vendor directory paths (used in tarball mode only) ----
AC_ARG_VAR([VENDOR_OUT], [Shared vendor cache root (optional; entries are keyed by vendor.tar.xz contents)])
VENDOR_OUT_USER_SET=false
if test -n "$VENDOR_OUT" && test "$IS_TARBALL_INSTALL" = "true"; then
  VENDOR_OUT_USER_SET=true
  VENDOR_OUT=$("${R_HOME}/bin/Rscript" "$abs_top_srcdir_cargo/tools/vendor-cache.R" prepare "$abs_top_srcdir_cargo" "$VENDOR_OUT") || AC_MSG_ERROR([Failed to prepare shared vendor cache])
else
  VENDOR_OUT="$abs_top_srcdir/vendor"
fi
VENDOR_OUT_CARGO="$VENDOR_OUT"
if test "x$CYGPATH" != "xno"; then
  VENDOR_OUT_CARGO="$($CYGPATH -m "$VENDOR_OUT")"
fi
AC_SUBST([VENDOR_OUT_USER_SET])
AC_SUBST([VENDOR_OUT])
AC_SUBST([VENDOR_OUT_CARGO])

dnl ---- monorepo detection (for source-mode dev override) ----
dnl Walk up looking for the miniextendr workspace root.
dnl When found, configure writes a [patch."<git-url>"] block into
dnl .cargo/config.toml so cargo resolves the three workspace crates against
dnl local sources instead of fetching the git URL. Edits to
dnl miniextendr-{api,lint,macros} propagate immediately on the next build.

dnl ---- explicit local framework checkout (minirextendr::use_local_miniextendr) ----
dnl A one-line .miniextendr-local file at the package root records an absolute
dnl path to a local miniextendr checkout. Dev-only: the file is gitignored and
dnl Rbuildignored, and tarball mode (inst/vendor.tar.xz) always wins below.
MONOREPO_ROOT=""
if test -f "$abs_top_srcdir/.miniextendr-local"; then
  _local_mx=$(head -n 1 "$abs_top_srcdir/.miniextendr-local")
  if test -n "$_local_mx" && test -f "$_local_mx/miniextendr-api/Cargo.toml"; then
    MONOREPO_ROOT="$_local_mx"
    AC_MSG_NOTICE([local miniextendr    = $_local_mx (.miniextendr-local)])
  else
    AC_MSG_WARN([.miniextendr-local ignored: miniextendr-api/Cargo.toml not found under '$_local_mx'])
  fi
fi
if test -z "$MONOREPO_ROOT"; then
_probe="$abs_top_srcdir"
for _i in 1 2 3 4 5; do
  _probe="$(dirname "$_probe")"
  if test "$_probe" = "/" || test "$_probe" = "."; then break; fi
  if test -f "$_probe/miniextendr-api/Cargo.toml"; then
    MONOREPO_ROOT="$_probe"
    break
  fi
done
fi

dnl Cargo path version (Windows-native if MSYS2)
MONOREPO_ROOT_CARGO="$MONOREPO_ROOT"
case "$host_os" in
  *msys*|*cygwin*|*mingw*)
    if test -n "$MONOREPO_ROOT" && test "x$CYGPATH" != "xno"; then
      MONOREPO_ROOT_CARGO="$($CYGPATH -m "$MONOREPO_ROOT")"
    fi
    ;;
esac

if test -n "$MONOREPO_ROOT"; then
  if test "$IS_TARBALL_INSTALL" = "true"; then
    AC_MSG_NOTICE([monorepo siblings    = $MONOREPO_ROOT (ignored — tarball mode takes precedence)])
  else
    AC_MSG_NOTICE([monorepo siblings    = $MONOREPO_ROOT (source-mode patch override active)])
  fi
fi

dnl ---- derive Cargo [env] block (R-ABI matching) ----
dnl Goal: every cargo invocation (local dev, CI, end-user R CMD INSTALL) inherits
dnl R-compatible toolchain settings so the Rust staticlib's ABI matches R's build.
dnl
dnl Shell env wins over '[env]' (no 'force = true') — users can still override
dnl via 'MACOSX_DEPLOYMENT_TARGET=12.0 R CMD INSTALL .' etc.
dnl
dnl Per-platform derivations:
dnl   macOS   : MACOSX_DEPLOYMENT_TARGET (4-step fallback: env → R config → otool → arch default).
dnl   Windows : a '@<:@target.<triple>@:>@ linker = ...' table for rtools gcc when detected (not an '@<:@env@:>@' entry).
dnl   Linux   : conservative — only AR_<target>/RANLIB_<target> overrides if R's are non-default.
dnl   All     : CARGO_NET_GIT_FETCH_WITH_CLI = "true" (works around in-tree rustls/CA issues).
dnl
dnl We pre-compute derivation variables here so AC_CONFIG_COMMANDS just writes
dnl the lines out. The block is emitted as the FIRST table in each install-mode
dnl branch of .cargo/config.toml (TOML table-scoping requires it).

dnl Rust target triple for *_<target> environment variables. Prefer the user's
dnl explicit CARGO_BUILD_TARGET; otherwise ask rustc for its default host.
CARGO_ENV_RUST_TARGET="$CARGO_BUILD_TARGET"
if test -z "$CARGO_ENV_RUST_TARGET"; then
  CARGO_ENV_RUST_TARGET=`"$RUSTC" -vV 2>/dev/null | $SED -n 's/^host: //p'`
fi

dnl Darwin: preserve public C symbols while letting ld discard unused Rust code.
dnl Host R cannot load wasm side modules. Do not pass Darwin flags to cross links.
AC_ARG_VAR([MINIEXTENDR_DEAD_STRIP], [Set to 0 to disable Darwin Rust symbol localization])
RUST_LINK_DEP=
RUST_LINK_ARG=
case "$host_os:$CARGO_ENV_RUST_TARGET:$MINIEXTENDR_DEAD_STRIP" in
  darwin*:*-apple-darwin:0) ;;
  darwin*:*-apple-darwin:*)
    RUST_LINK_DEP='../rust-target/rust-link.rsp'
    RUST_LINK_ARG="@$RUST_LINK_DEP"
    ;;
esac
dnl Only a Darwin dead-strip link can discard the private generator roots.
dnl Keep the Makevars switch (also part of the link-config stamp) distinct
dnl from the user's request: other targets always keep the normal writers.
AC_ARG_VAR([MINIEXTENDR_SPLIT_WRITERS], [Separate macOS wrapper generator: 1 to enable, 0 to disable (default: vendored release tarballs only)])
MX_DARWIN_WRITER_LINK=0
if test -n "$RUST_LINK_DEP"; then
  case "$MINIEXTENDR_SPLIT_WRITERS:$IS_TARBALL_INSTALL" in
    1:*|:true) MX_DARWIN_WRITER_LINK=1 ;;
  esac
fi
AC_SUBST([MX_DARWIN_WRITER_LINK])
AC_SUBST([RUST_LINK_DEP])
AC_SUBST([RUST_LINK_ARG])

dnl Uppercase + s/-/_/g, e.g. aarch64-apple-darwin -> AARCH64_APPLE_DARWIN.
CARGO_ENV_RUST_TARGET_UPPER=`echo "$CARGO_ENV_RUST_TARGET" | tr 'a-z-' 'A-Z_'`

dnl Default CARGO_NET_GIT_FETCH_WITH_CLI to "true" (works around in-tree
dnl rustls/CA failures) but let a value set outside configure win, via the same
dnl AC_ARG_VAR + ': ${VAR=default}' idiom used for CARGO_PROFILE / CARGO_HOME
dnl above. '=' (not ':=') defaults only when unset, so an externally-set value —
dnl including an explicit empty one — is preserved.
AC_ARG_VAR([CARGO_NET_GIT_FETCH_WITH_CLI],
  [Fetch cargo git deps via the system git CLI; "true" works around in-tree rustls/CA issues (default true)])
: ${CARGO_NET_GIT_FETCH_WITH_CLI="true"}

dnl --- macOS: derive MACOSX_DEPLOYMENT_TARGET ----
dnl Derivation order (first match wins, logged via AC_MSG_NOTICE):
dnl   1. Shell env MACOSX_DEPLOYMENT_TARGET (caller's value)
dnl   2. -mmac(os|osx)-version-min=X.Y in R CMD config {CC,CXX,FC}
dnl   3. otool -l "$R_HOME/bin/exec/R" → LC_BUILD_VERSION minos
dnl   4. Arch default: aarch64 → 14.0, x86_64 → 11.0 (per R-admin §macOS).
CARGO_ENV_MACOS_DEPLOY_TARGET=""
CARGO_ENV_MACOS_DEPLOY_SOURCE=""
case "$host_os" in
  darwin*)
    dnl Step 1: shell env wins (cargo [env] no-force semantics mean we could
    dnl emit it and shell would still win, but skipping emission keeps the
    dnl config.toml output stable across invocations with different env vars).
    if test -n "${MACOSX_DEPLOYMENT_TARGET}"; then
      CARGO_ENV_MACOS_DEPLOY_TARGET="$MACOSX_DEPLOYMENT_TARGET"
      CARGO_ENV_MACOS_DEPLOY_SOURCE="shell env"
    fi

    dnl Step 2: parse R CMD config CC / CXX / FC. clang spells it
    dnl '-mmacos-version-min'; legacy gfortran / older clang use '-mmacosx-version-min'.
    if test -z "$CARGO_ENV_MACOS_DEPLOY_TARGET"; then
      for _cfg_key in CC CXX FC; do
        _flag_val=`"${R_HOME}/bin/R" CMD config "$_cfg_key" 2>/dev/null \
          | $SED -n 's/.*-mmac[ox]*-version-min=\(@<:@0-9@:>@*\.@<:@0-9@:>@*\).*/\1/p' \
          | head -n1`
        if test -n "$_flag_val"; then
          CARGO_ENV_MACOS_DEPLOY_TARGET="$_flag_val"
          CARGO_ENV_MACOS_DEPLOY_SOURCE="R CMD config $_cfg_key"
          break
        fi
      done
    fi

    dnl Step 3: otool -l on R binary. LC_BUILD_VERSION's 'minos' field is
    dnl the authoritative target R was linked against.
    if test -z "$CARGO_ENV_MACOS_DEPLOY_TARGET"; then
      if command -v otool >/dev/null 2>&1; then
        _otool_val=`otool -l "${R_HOME}/bin/exec/R" 2>/dev/null \
          | awk '/LC_BUILD_VERSION/ {found=1} found && /minos/ {print $2; exit}'`
        if test -n "$_otool_val"; then
          CARGO_ENV_MACOS_DEPLOY_TARGET="$_otool_val"
          CARGO_ENV_MACOS_DEPLOY_SOURCE="otool LC_BUILD_VERSION"
        fi
      fi
    fi

    dnl Step 4: arch default. R-admin (Sec. "macOS") states current CRAN
    dnl targets are macOS 14.0 (arm64) and 11.0 (Intel).
    if test -z "$CARGO_ENV_MACOS_DEPLOY_TARGET"; then
      case "$host_cpu" in
        arm64|aarch64) CARGO_ENV_MACOS_DEPLOY_TARGET="14.0" ;;
        *)             CARGO_ENV_MACOS_DEPLOY_TARGET="11.0" ;;
      esac
      CARGO_ENV_MACOS_DEPLOY_SOURCE="arch default ($host_cpu)"
    fi

    AC_MSG_NOTICE([MACOSX_DEPLOYMENT_TARGET = $CARGO_ENV_MACOS_DEPLOY_TARGET (source: $CARGO_ENV_MACOS_DEPLOY_SOURCE)])
    ;;
esac

dnl --- Windows: derive rtools gcc linker path ----
dnl Strategy: R CMD config CC's first token is the C compiler path. If its
dnl sibling 'gcc' (or 'gcc.exe') exists, use that as the cargo linker for
dnl x86_64-pc-windows-gnu / aarch64-pc-windows-gnu. This pins cargo to rtools'
dnl gcc rather than whichever gcc happens to be on PATH (MSYS2's, etc).
CARGO_ENV_WIN_LINKER=""
case "$host_os" in
  *msys*|*cygwin*|*mingw*)
    _r_cc=`"${R_HOME}/bin/R" CMD config CC 2>/dev/null | awk '{print $1}'`
    dnl R's CC is a bare 'gcc' on Rtools (found through PATH): resolve it to a path.
    case "$_r_cc" in
      */*) ;;
      ?*) _r_cc_path=`command -v "$_r_cc" 2>/dev/null`
          test -n "$_r_cc_path" && _r_cc="$_r_cc_path" ;;
    esac
    if test -n "$_r_cc"; then
      _r_cc_bindir=`dirname "$_r_cc"`
      for _gcc_cand in "$_r_cc_bindir/gcc.exe" "$_r_cc_bindir/gcc"; do
        if test -x "$_gcc_cand"; then
          dnl Cargo's [env] consumes the path raw; TOML needs forward slashes.
          dnl 'cygpath -m' produces a Windows-native path with forward slashes,
          dnl which is exactly what cargo's TOML parser wants.
          _gcc_native="$_gcc_cand"
          if test "x$CYGPATH" != "xno"; then
            _gcc_native=`"$CYGPATH" -m "$_gcc_cand" 2>/dev/null || echo "$_gcc_cand"`
          fi
          CARGO_ENV_WIN_LINKER="$_gcc_native"
          break
        fi
      done
    fi
    if test -n "$CARGO_ENV_WIN_LINKER"; then
      AC_MSG_NOTICE([rtools linker        = $CARGO_ENV_WIN_LINKER])
    else
      AC_MSG_NOTICE([rtools linker        = (not detected — cargo will use default gcc on PATH)])
    fi
    ;;
esac

dnl --- AR / RANLIB overrides (all platforms, only if non-default) ----
dnl R may be configured with a non-default AR/RANLIB (e.g. a cross-toolchain
dnl prefix). Cargo's default is 'ar' / 'ranlib', so we only emit overrides
dnl when R's values differ — otherwise we'd just add noise to the config.
CARGO_ENV_R_AR=`"${R_HOME}/bin/R" CMD config AR 2>/dev/null`
CARGO_ENV_R_RANLIB=`"${R_HOME}/bin/R" CMD config RANLIB 2>/dev/null`

dnl --- LTO: mirror R's --enable-lto into cargo profile LTO ----
dnl R's '--enable-lto' substitutes a value into the LTO make variable
dnl (typically '-flto', but users can pass 'LTO=-flto=thin' etc).
dnl We map the flag space onto cargo's profile.lto values:
dnl   -flto=thin              -> "thin"
dnl   -flto=fat | -flto=full  -> "fat"
dnl   -flto* (anything else)  -> "thin"  (conservative)
dnl   empty                   -> ""      (no emission)
CARGO_ENV_PROFILE_LTO=""
_r_lto=`"${R_HOME}/bin/R" CMD config LTO 2>/dev/null`
case "$_r_lto" in
  *-flto=thin*)              CARGO_ENV_PROFILE_LTO="thin" ;;
  *-flto=fat*|*-flto=full*)  CARGO_ENV_PROFILE_LTO="fat"  ;;
  *-flto*)                   CARGO_ENV_PROFILE_LTO="thin" ;;
  *)                         CARGO_ENV_PROFILE_LTO=""     ;;
esac
if test -n "$CARGO_ENV_PROFILE_LTO"; then
  AC_MSG_NOTICE([R LTO flag           = $_r_lto (cargo profile lto: $CARGO_ENV_PROFILE_LTO)])
fi

dnl --- CFLAGS / CXXFLAGS: ABI-only allowlist from R config ----
dnl Cargo applies CFLAGS_<target> and CXXFLAGS_<target> to *every* transitive
dnl C/C++ build script (cc, cmake, etc.). R's raw CFLAGS contain R-specific
dnl -I paths, R-private defines, and warning flags that have no business in
dnl cargo deps. We allowlist a small set of ABI-affecting flags; everything
dnl else is stripped. See issue A2-ai/miniextendr#598 for the full rationale table.
CARGO_ENV_ABI_CFLAGS=""
CARGO_ENV_ABI_CXXFLAGS=""

_r_cflags=`"${R_HOME}/bin/R" CMD config CFLAGS 2>/dev/null`
_r_cxxflags=`"${R_HOME}/bin/R" CMD config CXXFLAGS 2>/dev/null`

dnl Allowlist regex. Keep ABI-affecting flags only:
dnl   -march=, -mtune=, -mfpmath=, -mfpu=, -mfloat-abi=, -mabi=, -m{sse,avx,ssse,pclmul,aes},
dnl   -pthread, -D_REENTRANT, -fopenmp[=…]
dnl No character classes are used (no '[...]'), so no m4 bracket escaping needed.
_abi_allow_re='^-march=|^-mtune=|^-mfpmath=|^-mfpu=|^-mfloat-abi=|^-mabi=|^-msse|^-mavx|^-mssse|^-mpclmul|^-maes|^-pthread$|^-D_REENTRANT$|^-fopenmp'

if test -n "$_r_cflags"; then
  CARGO_ENV_ABI_CFLAGS=`echo "$_r_cflags" | tr ' ' '\n' | grep -E "$_abi_allow_re" | tr '\n' ' ' | $SED 's/ *$//'`
fi
if test -n "$_r_cxxflags"; then
  CARGO_ENV_ABI_CXXFLAGS=`echo "$_r_cxxflags" | tr ' ' '\n' | grep -E "$_abi_allow_re" | tr '\n' ' ' | $SED 's/ *$//'`
fi

dnl wasm32/webR: force -fPIC into the cargo C/C++ build-script flags.
dnl
dnl cc-rs hard-excludes the wasm32/wasm64 arch from its default '-fPIC' logic
dnl (cc 1.2 src/lib.rs: the PIC default is '... && target.arch != "wasm32" &&
dnl target.arch != "wasm64"'), and '-C relocation-model=pic' does NOT change
dnl this — cc keys off the arch, not CARGO_CFG_RELOCATION_MODEL. Pure-Rust deps
dnl are fine (the emscripten target emits PIC by default), but any cc-built C
dnl dependency (e.g. zstd-sys's bundled libzstd) then produces non-PIC objects.
dnl emscripten SIDE_MODULE links demand position-independent objects, so the
dnl link fails: 'relocation R_WASM_MEMORY_ADDR_SLEB cannot be used against
dnl symbol .L.str.N; recompile with -fPIC'. cc reads CFLAGS_<target> (form #1,
dnl literal dashed triple) and appends it verbatim, so this reaches every
dnl transitive C/C++ build script. Native builds are untouched (gated on
dnl is_wasm_install). Surfaced by the zstd optional integration (A2-ai/miniextendr#1005).
if test "$is_wasm_install" = true; then
  if test -n "$CARGO_ENV_ABI_CFLAGS"; then
    CARGO_ENV_ABI_CFLAGS="$CARGO_ENV_ABI_CFLAGS -fPIC"
  else
    CARGO_ENV_ABI_CFLAGS="-fPIC"
  fi
  if test -n "$CARGO_ENV_ABI_CXXFLAGS"; then
    CARGO_ENV_ABI_CXXFLAGS="$CARGO_ENV_ABI_CXXFLAGS -fPIC"
  else
    CARGO_ENV_ABI_CXXFLAGS="-fPIC"
  fi
fi

if test -n "$CARGO_ENV_ABI_CFLAGS"; then
  AC_MSG_NOTICE([cargo CFLAGS_<target>  = $CARGO_ENV_ABI_CFLAGS])
fi
if test -n "$CARGO_ENV_ABI_CXXFLAGS"; then
  AC_MSG_NOTICE([cargo CXXFLAGS_<target>= $CARGO_ENV_ABI_CXXFLAGS])
fi

dnl Individual env-derivation variables are propagated to AC_CONFIG_COMMANDS
dnl via the trailing variable-pass list, and the [env] block body is composed
dnl inline inside that shell context. Pre-composing here and passing a single
dnl newline-separated string trips on AC_CONFIG_COMMANDS' heredoc-style
dnl variable propagation (embedded '"' breaks the outer assignment quoting).

dnl ---- output files ----
dnl AC_CONFIG_FILES handles Makevars and the win.def. The cargo config is
dnl written by AC_CONFIG_COMMANDS below because its contents differ across
dnl the three install modes (tarball / source-monorepo / source-only).
AS_MKDIR_P([src/rust/.cargo])

AC_CONFIG_FILES([
  src/Makevars:src/Makevars.in
  src/$PACKAGE_NAME-win.def:src/win.def.in
])

dnl ---- 1) Tarball install: unpack inst/vendor.tar.xz ----
dnl Source mode is a no-op here. We unpack the vendor tarball before
dnl writing the cargo config so the [source.vendored-sources] directory
dnl actually exists by the time cargo runs.
AC_CONFIG_COMMANDS([unpack-vendor-tarball],
[
  if test "$IS_TARBALL_INSTALL" = "true"; then
    if test ! -d "$VENDOR_OUT" || test -z "`ls -A \"$VENDOR_OUT\" 2>/dev/null`"; then
      echo "configure: tarball install — unpacking inst/vendor.tar.xz"
      "$R_HOME/bin/Rscript" "$abs_top_srcdir_cargo/tools/vendor-cache.R" unpack "$abs_top_srcdir_cargo/inst/vendor.tar.xz" "$abs_top_srcdir_cargo" || exit 1
    else
      echo "configure: tarball install — vendor/ already populated"
    fi
    dnl AUDIT-427: checksum strip removed. PR A2-ai/miniextendr#408 rewrote cargo-revendor to
    dnl preserve the original 'package' field in each .cargo-checksum.json
    dnl (matching the lockfile's 'checksum = "..."' line). Cargo can therefore
    dnl verify checksums end-to-end; stripping them discards a valid integrity
    dnl check. See issue A2-ai/miniextendr#427 and tools/lock-shape-check.R which explicitly
    dnl documents that checksum lines are allowed in tarball-shape locks.
  fi
],
[IS_TARBALL_INSTALL="$IS_TARBALL_INSTALL"
 R_HOME="$R_HOME"
 abs_top_srcdir_cargo="$abs_top_srcdir_cargo"
 VENDOR_OUT="$VENDOR_OUT"])

dnl ---- 2) Write .cargo/config.toml per install mode ----
dnl
dnl Tarball install (the [source.*] tables are vendor/.cargo-config.toml,
dnl as cargo-revendor wrote it, with only its directory relocated):
dnl   [source.crates-io]                      replace-with = "vendored-sources"
dnl   [source."git+<url>[?rev=|?branch=|?tag=...]"]
dnl                                           replace-with = "vendored-sources"
dnl   [source.vendored-sources]               directory = "<vendor>"
dnl   [build]                                 target-dir = "<rust-target>"
dnl
dnl Source install + monorepo:
dnl   [patch."https://github.com/A2-ai/miniextendr"]
dnl     miniextendr-api    = { path = "<root>/miniextendr-api" }
dnl     miniextendr-lint   = { path = "<root>/miniextendr-lint" }
dnl     miniextendr-macros = { path = "<root>/miniextendr-macros" }
dnl   [build]                                 target-dir = "<rust-target>"
dnl
dnl Source install + no monorepo:
dnl   [build]                                 target-dir = "<rust-target>"
dnl   (cargo follows the git URL declared in Cargo.toml)
dnl
dnl WARNING: stale inst/vendor.tar.xz hazard.
dnl   The source-checkout guard above rejects a leaked archive. Recovery must
dnl   restore a frozen src/rust/Cargo.toml as well as remove the archive: see
dnl   the guard's message.
AC_CONFIG_COMMANDS([cargo-config],
[
  RPKG_CFG="src/rust/.cargo/config.toml"
  rm -f "$RPKG_CFG"

  dnl '[env]' is emitted as the FIRST table in every branch. TOML table-scoping
  dnl makes any later '[…]' heading end the previous table — so '[env]' must
  dnl precede '[source.*]' / '[patch.*]' / '[build]' to stay independent.
  dnl Cargo applies these to every cargo invocation in this package. Shell env
  dnl wins (no 'force = true'), so users can override case-by-case.
  dnl
  dnl Derivation variables are passed individually via the variable-pass list
  dnl (see second arg) — composing the body here keeps quoting predictable.
  emit_env_block() {
    echo "@<:@env@:>@"
    if test -n "$CARGO_ENV_MACOS_DEPLOY_TARGET"; then
      echo "MACOSX_DEPLOYMENT_TARGET = \"$CARGO_ENV_MACOS_DEPLOY_TARGET\""
    fi
    echo "CARGO_NET_GIT_FETCH_WITH_CLI = \"$CARGO_NET_GIT_FETCH_WITH_CLI\""
    if test -n "$CARGO_ENV_R_AR" && test "$CARGO_ENV_R_AR" != "ar"; then
      echo "AR_$CARGO_ENV_RUST_TARGET = \"$CARGO_ENV_R_AR\""
    fi
    if test -n "$CARGO_ENV_R_RANLIB" && test "$CARGO_ENV_R_RANLIB" != "ranlib"; then
      echo "RANLIB_$CARGO_ENV_RUST_TARGET = \"$CARGO_ENV_R_RANLIB\""
    fi
    if test -n "$CARGO_ENV_PROFILE_LTO"; then
      CARGO_ENV_PROFILE_UPPER=`echo "$CARGO_PROFILE" | tr 'a-z' 'A-Z'`
      echo "CARGO_PROFILE_${CARGO_ENV_PROFILE_UPPER}_LTO = \"$CARGO_ENV_PROFILE_LTO\""
    fi
    if test -n "$CARGO_ENV_ABI_CFLAGS"; then
      echo "CFLAGS_$CARGO_ENV_RUST_TARGET = \"$CARGO_ENV_ABI_CFLAGS\""
    fi
    if test -n "$CARGO_ENV_ABI_CXXFLAGS"; then
      echo "CXXFLAGS_$CARGO_ENV_RUST_TARGET = \"$CARGO_ENV_ABI_CXXFLAGS\""
    fi
    echo ""
    dnl Windows: pin cargo's linker to Rtools' gcc. This is a '@<:@target.*@:>@'
    dnl table, not an '@<:@env@:>@' entry: cargo reads CARGO_TARGET_<triple>_LINKER
    dnl from its own process environment, and '@<:@env@:>@' only reaches the
    dnl processes cargo spawns (build scripts, rustc).
    if test -n "$CARGO_ENV_WIN_LINKER"; then
      case "$CARGO_ENV_RUST_TARGET" in
        *-pc-windows-gnu*)
          echo "@<:@target.$CARGO_ENV_RUST_TARGET@:>@"
          echo "linker = \"$CARGO_ENV_WIN_LINKER\""
          echo ""
          ;;
      esac
    fi
  }

  if test "$IS_TARBALL_INSTALL" = "true"; then
    dnl cargo-revendor stores the source replacements 'cargo vendor' printed
    dnl in vendor/.cargo-config.toml. Cargo matches a replacement by the exact
    dnl source id, so only that list covers Git dependencies pinned by rev,
    dnl branch or tag and Git dependencies reached only transitively; a scan
    dnl of Cargo.toml cannot see either (A2-ai/miniextendr#1555). An archive without the file
    dnl was not made by cargo-revendor and cannot build offline.
    if test ! -r "$VENDOR_OUT/.cargo-config.toml"; then
      echo "configure: error: inst/vendor.tar.xz has no vendor/.cargo-config.toml, so the" >&2
      echo "  vendored sources cannot be mapped for an offline build. Rebuild the archive" >&2
      echo "  with cargo-revendor (minirextendr::miniextendr_vendor() runs it), then" >&2
      echo "  rebuild the package tarball." >&2
      exit 1
    fi
    {
      echo "# Autogenerated by configure — DO NOT EDIT"
      echo "# Tarball install: the source replacements cargo-revendor recorded in"
      echo "# vendor/.cargo-config.toml, redirected to the unpacked inst/vendor.tar.xz."
      echo ""
      emit_env_block
      dnl Copy the file verbatim and relocate only its vendored-sources
      dnl directory to the package or shared cache used for this installation.
      while IFS= read -r _line || test -n "$_line"; do
        case "$_line" in
          'directory = '*) printf '%s\n' "directory = \"$VENDOR_OUT_CARGO\"" ;;
          *) printf '%s\n' "$_line" ;;
        esac
      done < "$VENDOR_OUT/.cargo-config.toml"
      echo ""
      echo "@<:@build@:>@"
      echo "target-dir = \"$CARGO_TARGET_DIR_CARGO\""
      if test "$VENDOR_OUT_USER_SET" = "true"; then
        echo ""
        "$R_HOME/bin/Rscript" "$abs_top_srcdir_cargo/tools/vendor-cache.R" config "$abs_top_srcdir_cargo" "$VENDOR_OUT_CARGO" || exit 1
      fi
    } > "$RPKG_CFG"
    echo "configure: wrote $RPKG_CFG (tarball mode)"

  elif test -n "$MONOREPO_ROOT"; then
    {
      echo "# Autogenerated by configure — DO NOT EDIT"
      echo "# Source install (monorepo): patch the miniextendr git source to"
      echo "# resolve against local workspace crates."
      echo ""
      emit_env_block
      echo '@<:@patch."https://github.com/A2-ai/miniextendr"@:>@'
      echo "miniextendr-api    = { path = \"$MONOREPO_ROOT_CARGO/miniextendr-api\" }"
      echo "miniextendr-lint   = { path = \"$MONOREPO_ROOT_CARGO/miniextendr-lint\" }"
      echo "miniextendr-macros = { path = \"$MONOREPO_ROOT_CARGO/miniextendr-macros\" }"
      echo ""
      echo "@<:@build@:>@"
      echo "target-dir = \"$CARGO_TARGET_DIR_CARGO\""
    } > "$RPKG_CFG"
    echo "configure: wrote $RPKG_CFG (from-source mode, monorepo override)"

  else
    {
      echo "# Autogenerated by configure — DO NOT EDIT"
      echo "# Source install (no monorepo): cargo follows the git URL"
      echo "# declared in Cargo.toml. First build downloads, subsequent"
      echo "# builds use cargo's git cache."
      echo ""
      emit_env_block
      echo "@<:@build@:>@"
      echo "target-dir = \"$CARGO_TARGET_DIR_CARGO\""
    } > "$RPKG_CFG"
    echo "configure: wrote $RPKG_CFG (from-source mode, no monorepo siblings)"
  fi

  dnl The full integration package exceeds Mach-O's 24-bit DWARF unwind
  dnl offsets at opt-level 0. Keep debug assertions and native registration.
  case "$CARGO_ENV_RUST_TARGET:$CARGO_PROFILE" in
    *-apple-darwin:dev)
      {
        echo ""
        echo "@<:@profile.dev@:>@"
        echo "opt-level = 1"
      } >> "$RPKG_CFG"
      ;;
  esac
],
[IS_TARBALL_INSTALL="$IS_TARBALL_INSTALL"
 VENDOR_OUT_USER_SET="$VENDOR_OUT_USER_SET"
 R_HOME="$R_HOME"
 abs_top_srcdir_cargo="$abs_top_srcdir_cargo"
 MONOREPO_ROOT="$MONOREPO_ROOT"
 MONOREPO_ROOT_CARGO="$MONOREPO_ROOT_CARGO"
 VENDOR_OUT="$VENDOR_OUT"
 VENDOR_OUT_CARGO="$VENDOR_OUT_CARGO"
 CARGO_TARGET_DIR_CARGO="$CARGO_TARGET_DIR_CARGO"
 CARGO_ENV_MACOS_DEPLOY_TARGET="$CARGO_ENV_MACOS_DEPLOY_TARGET"
 CARGO_NET_GIT_FETCH_WITH_CLI="$CARGO_NET_GIT_FETCH_WITH_CLI"
 CARGO_ENV_WIN_LINKER="$CARGO_ENV_WIN_LINKER"
 CARGO_ENV_RUST_TARGET="$CARGO_ENV_RUST_TARGET"
 CARGO_ENV_RUST_TARGET_UPPER="$CARGO_ENV_RUST_TARGET_UPPER"
 CARGO_ENV_R_AR="$CARGO_ENV_R_AR"
 CARGO_ENV_R_RANLIB="$CARGO_ENV_R_RANLIB"
 CARGO_ENV_PROFILE_LTO="$CARGO_ENV_PROFILE_LTO"
 CARGO_PROFILE="$CARGO_PROFILE"
 CARGO_ENV_ABI_CFLAGS="$CARGO_ENV_ABI_CFLAGS"
 CARGO_ENV_ABI_CXXFLAGS="$CARGO_ENV_ABI_CXXFLAGS"])

dnl ---- 3) Cargo.lock shape check (tarball mode only) ----
dnl In tarball mode, tools/lock-shape-check.R rejects any source = "path+..."
dnl entry: a git dependency must stay locked as git+<url>#<sha> for offline
dnl source replacement to match it; registry crates keep their registry
dnl source. checksum = lines are allowed (A2-ai/miniextendr#408). Drift is
dnl fatal at offline install time; we catch it here before cargo starts
dnl building.
dnl In source mode, cargo silently rewrites the lock; drift is tolerated.
AC_CONFIG_COMMANDS([lock-shape-check],
[
  if test "$IS_TARBALL_INSTALL" = "true"; then
    if "${R_HOME}/bin/Rscript" tools/lock-shape-check.R "tarball" "src/rust/Cargo.lock"; then
      echo "configure: lock-shape OK"
    else
      AC_MSG_ERROR([Cargo.lock shape drift detected in tarball mode; see message above])
    fi
  fi
],
[IS_TARBALL_INSTALL="$IS_TARBALL_INSTALL"
 R_HOME="$R_HOME"])

dnl ---- 4) Cargo.lock compatibility ----
dnl Older cargo releases (<1.78) cannot read lockfile version 4. Regenerate
dnl in-place if the toolchain on this machine can't read what's committed.
AC_CONFIG_COMMANDS([cargo-lockfile-compat],
[
  LOCKFILE_PATH="src/rust/Cargo.lock"
  if test -f "$LOCKFILE_PATH"; then
    LOCKFILE_VERSION="$("$SED" -n 's/^version = //p' "$LOCKFILE_PATH" | head -n1)"
  else
    LOCKFILE_VERSION=""
  fi

  CARGO_VERSION="$( $CARGO_CMD --version | "$SED" 's/cargo \(@<:@0-9@:>@*\.@<:@0-9@:>@*\.@<:@0-9@:>@*\).*/\1/' )"
  CARGO_MAJOR=`echo "$CARGO_VERSION" | cut -d. -f1`
  CARGO_MINOR=`echo "$CARGO_VERSION" | cut -d. -f2`

  if test -n "$LOCKFILE_VERSION" && test "$LOCKFILE_VERSION" -ge 4; then
    if test "$CARGO_MAJOR" -lt 1 || \
       (test "$CARGO_MAJOR" -eq 1 && test "$CARGO_MINOR" -lt 78); then
      echo "configure: WARNING: cargo $CARGO_VERSION cannot read Cargo.lock v$LOCKFILE_VERSION; regenerating" >&2
      rm -f "$LOCKFILE_PATH"
      $CARGO_CMD generate-lockfile --manifest-path src/rust/Cargo.toml $CARGO_OFFLINE_FLAG
      _gen_status=$?
      if test $_gen_status -ne 0; then
        echo "configure: error: cargo generate-lockfile failed with status $_gen_status" >&2
        exit 1
      fi
    fi
  fi
],
[CARGO_CMD="$CARGO_CMD" CARGO_OFFLINE_FLAG="$CARGO_OFFLINE_FLAG" SED="$SED"])

dnl ---- 5) Ensure Cargo.lock exists ----
AC_CONFIG_COMMANDS([post-config],
[
  if test ! -f "src/rust/Cargo.lock"; then
    $CARGO_CMD generate-lockfile --manifest-path src/rust/Cargo.toml $CARGO_OFFLINE_FLAG
  fi
],
[CARGO_CMD="$CARGO_CMD" CARGO_OFFLINE_FLAG="$CARGO_OFFLINE_FLAG"])

AC_OUTPUT
