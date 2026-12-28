/* Standalone numeric prototypes for tests/perf/matrix-contracts/run.R. */
#define R_NO_REMAP
#include <R.h>
#include <Rinternals.h>
#include <R_ext/Altrep.h>
#include <stdint.h>
#include <Rversion.h>
#include <stddef.h>
#include <string.h>

enum { BLOCK = 64 };

static void shape(SEXP x, int *nr, int *nc) {
    if (TYPEOF(x) != REALSXP || !Rf_isMatrix(x))
        Rf_error("expected a double matrix");
    SEXP dim = PROTECT(Rf_getAttrib(x, R_DimSymbol));
    *nr = INTEGER_ELT(dim, 0);
    *nc = INTEGER_ELT(dim, 1);
    if (*nr < 0 || *nc < 0 ||
        (double)*nr * *nc > R_XLEN_T_MAX ||
        (R_xlen_t)*nr * *nc != XLENGTH(x))
        Rf_error("invalid matrix extent");
    UNPROTECT(1);
}

static R_xlen_t read_block(SEXP x, R_xlen_t start, R_xlen_t n, double *buf) {
    R_xlen_t got = REAL_GET_REGION(x, start, n, buf);
    if (got < 1 || got > n) Rf_error("invalid region count");
    return got;
}

/* Returns the one-based match (zero if absent), values obtained, and calls. */
SEXP probe_find(SEXP x, SEXP column, SEXP target, SEXP block) {
    int nr, nc;
    shape(x, &nr, &nc);
    int col = Rf_asInteger(column), size = Rf_asInteger(block);
    if (col < 1 || col > nc || size < 1 || size > BLOCK) Rf_error("invalid selection");
    double needle = Rf_asReal(target), scratch[BLOCK];
    R_xlen_t start = (R_xlen_t)(col - 1) * nr, loaded = 0, match = 0, calls = 0;
    while (loaded < nr && !match) {
        R_xlen_t wanted = nr - loaded < size ? nr - loaded : size;
        R_xlen_t got = read_block(x, start + loaded, wanted, scratch);
        ++calls;
        for (R_xlen_t i = 0; i < got; ++i)
            if (scratch[i] == needle) { match = loaded + i + 1; break; }
        loaded += got;
    }
    SEXP out = PROTECT(Rf_allocVector(REALSXP, 3));
    REAL(out)[0] = (double)match;
    REAL(out)[1] = (double)loaded;
    REAL(out)[2] = (double)calls;
    UNPROTECT(1);
    return out;
}

/* Scan exactly one row in column order, without touching the gaps. */
SEXP probe_find_row(SEXP x, SEXP row, SEXP target) {
    int nr, nc;
    shape(x, &nr, &nc);
    int which = Rf_asInteger(row);
    if (which < 1 || which > nr) Rf_error("invalid row");
    double needle = Rf_asReal(target);
    for (int col = 0; col < nc; ++col) {
        R_xlen_t offset = (R_xlen_t)col * nr + (which - 1);
        if (REAL_ELT(x, offset) == needle) return Rf_ScalarInteger(col + 1);
    }
    return Rf_ScalarInteger(0);
}

/* Explicit metadata policy for this same-shape value edit. */
static void check_edit_attributes(SEXP x) {
    if (Rf_isObject(x) || Rf_isS4(x)) Rf_error("classed matrix needs its own edit policy");
#if R_VERSION >= R_Version(4, 6, 0)
    SEXP names = PROTECT(R_getAttribNames(x));
    for (R_xlen_t i = 0; i < XLENGTH(names); ++i) {
        const char *name = CHAR(STRING_ELT(names, i));
        if (strcmp(name, "names") && strcmp(name, "dim") && strcmp(name, "dimnames"))
            Rf_error("unsupported edit attribute");
    }
    UNPROTECT(1);
#else
    for (SEXP at = ATTRIB(x); at != R_NilValue; at = CDR(at)) {
        SEXP name = TAG(at);
        if (name != R_NamesSymbol && name != R_DimSymbol && name != R_DimNamesSymbol)
            Rf_error("unsupported edit attribute");
    }
#endif
}

SEXP probe_edit(SEXP x, SEXP write, SEXP abort_edit) {
    int nr, nc;
    shape(x, &nr, &nc);
    if (!Rf_asLogical(write)) return x;
    check_edit_attributes(x);
    SEXP out = PROTECT(Rf_allocMatrix(REALSXP, nr, nc));
    SHALLOW_DUPLICATE_ATTRIB(out, x);
    R_xlen_t n = XLENGTH(out);
    double scratch[BLOCK];
    for (R_xlen_t start = 0; start < n; ) {
        R_xlen_t wanted = n - start < BLOCK ? n - start : BLOCK;
        R_xlen_t got = read_block(x, start, wanted, scratch);
        memcpy(REAL(out) + start, scratch, (size_t)got * sizeof(double));
        start += got;
    }
    if (n) REAL(out)[0] = -42.0;
    if (Rf_asLogical(abort_edit)) Rf_error("abandoned private edit");
    UNPROTECT(1);
    return out;
}

SEXP probe_same(SEXP a, SEXP b) { return Rf_ScalarLogical(a == b); }
SEXP probe_buffer(SEXP x) { return Rf_ScalarLogical(REAL_OR_NULL(x) != NULL); }

/* Read-only experiment: one patched slot, base rooted in data1. */
static R_altrep_class_t patched_class;

static R_xlen_t patched_length(SEXP x) { return XLENGTH(R_altrep_data1(x)); }

static double patched_elt(SEXP x, R_xlen_t i) {
    SEXP patch = R_altrep_data2(x);
    if (i == (R_xlen_t)REAL_ELT(patch, 0)) return REAL_ELT(patch, 1);
    return REAL_ELT(R_altrep_data1(x), i);
}

static R_xlen_t patched_region(SEXP x, R_xlen_t start, R_xlen_t n, double *buf) {
    if (n <= 0 || start >= patched_length(x)) return 0;
    SEXP patch = R_altrep_data2(x);
    R_xlen_t at = (R_xlen_t)REAL_ELT(patch, 0);
    if (start == at) {
        buf[0] = REAL_ELT(patch, 1);
        return 1;
    }
    if (start < at && n > at - start) n = at - start;
    return REAL_GET_REGION(R_altrep_data1(x), start, n, buf);
}

void R_init_matrix_contracts(DllInfo *dll) {
    patched_class = R_make_altreal_class("one_patch", "matrix_contracts", dll);
    R_set_altrep_Length_method(patched_class, patched_length);
    R_set_altreal_Elt_method(patched_class, patched_elt);
    R_set_altreal_Get_region_method(patched_class, patched_region);
}

SEXP probe_patch(SEXP x, SEXP index, SEXP value) {
    int nr, nc;
    shape(x, &nr, &nc);
    check_edit_attributes(x);
    double pos = Rf_asReal(index);
    if (!R_FINITE(pos) || pos < 1 || pos > (double)XLENGTH(x) || pos != (double)(R_xlen_t)pos)
        Rf_error("invalid patch position");
    SEXP patch = PROTECT(Rf_allocVector(REALSXP, 2));
    REAL(patch)[0] = pos - 1;
    REAL(patch)[1] = Rf_asReal(value);
    SEXP out = PROTECT(R_new_altrep(patched_class, x, patch));
    SHALLOW_DUPLICATE_ATTRIB(out, x);
    UNPROTECT(2);
    return out;
}

struct fill_status { int code; int joined; };
extern struct fill_status probe_fill_slots(double *, size_t, size_t, int);

SEXP probe_build(SEXP rows, SEXP cols, SEXP failure) {
    int nr = Rf_asInteger(rows), nc = Rf_asInteger(cols), mode = Rf_asInteger(failure);
    SEXP out = PROTECT(Rf_allocMatrix(REALSXP, nr, nc));
    size_t n = (size_t)XLENGTH(out);
    if (n > PTRDIFF_MAX / sizeof(double)) Rf_error("matrix exceeds Rust slice size");
    struct fill_status status = probe_fill_slots(n ? REAL(out) : NULL, n, (size_t)nr, mode);
    if (status.code) Rf_error("fill failed (code %d, joined %d)", status.code, status.joined);
    UNPROTECT(1);
    return out;
}
