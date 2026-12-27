/* An independent C caller of the two installed packages' Rust Counter shims. */
#define R_NO_REMAP
#include <mx_abi.h>
#include <R_ext/Rdynload.h>
#include <inttypes.h>
#include <stdio.h>
#include <string.h>

typedef mx_erased *(*get_fn)(SEXP);
typedef const void *(*query_fn)(SEXP, mx_tag);

/* The first three slots of Counter in shared-traits/src/lib.rs, in order. */
typedef struct {
    mx_meth value;
    mx_meth increment;
    mx_meth add;
} counter_prefix;

SEXP probe_counter(SEXP package, SEXP owner, SEXP tag, SEXP method, SEXP arg) {
    const char *name = CHAR(STRING_ELT(package, 0));
    get_fn get = (get_fn)R_GetCCallable(name, "mx_get");
    query_fn query = (query_fn)R_GetCCallable(name, "mx_query");

    /* debug_tag_counter() prints the high half first. */
    mx_tag id;
    if (sscanf(CHAR(STRING_ELT(tag, 0)), "%16" SCNx64 "%16" SCNx64, &id.hi, &id.lo) != 2)
        Rf_error("invalid Counter tag");
    const counter_prefix *methods = query(owner, id);
    if (!methods)
        return R_NilValue;

    /* The .Call argument roots the receiver. Only its shim interprets data. */
    mx_erased *object = get(owner);
    if (!object)
        Rf_error("mx_get failed after a successful mx_query");
    void *data = (char *)object + object->base->data_offset;
    const char *op = CHAR(STRING_ELT(method, 0));
    if (!strcmp(op, "value"))
        return methods->value(data, 0, NULL);
    if (!strcmp(op, "increment"))
        return methods->increment(data, 0, NULL);
    if (!strcmp(op, "add"))
        return methods->add(data, 1, &arg);
    Rf_error("unknown Counter method");
}
