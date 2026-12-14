/* C consumer of the installed header and the package's registered callables. */
#define R_NO_REMAP
#include <mx_abi.h>
#include <R_ext/Rdynload.h>

typedef SEXP (*wrap_fn)(mx_erased *);
typedef mx_erased *(*get_fn)(SEXP);
typedef const void *(*query_fn)(SEXP, mx_tag);

/* Check the declarations without introducing a link dependency on the DLL. */
_Static_assert(_Generic(&mx_wrap, wrap_fn: 1, default: 0), "mx_wrap signature");
_Static_assert(_Generic(&mx_get, get_fn: 1, default: 0), "mx_get signature");
_Static_assert(_Generic(&mx_query, query_fn: 1, default: 0), "mx_query signature");
_Static_assert(sizeof(mx_tag) == 16 && offsetof(mx_tag, hi) == 8, "mx_tag layout");

typedef struct {
    mx_erased header;
    int value;
} counter;

static int drops;

static void release(mx_erased *ptr) {
    ++drops;
    R_Free(ptr);
}

static SEXP read_value(void *data, int argc, const SEXP *argv) {
    return argc == 1 && *(int *)data == 42 ? argv[0] : R_NilValue;
}

static SEXP read_owner(void *data, SEXP owner, int argc, const SEXP *argv) {
    return read_value(data, argc, argv) == owner ? owner : R_NilValue;
}

_Static_assert(_Generic(&read_value, mx_meth: 1, default: 0), "mx_meth signature");
_Static_assert(_Generic(&read_owner, mx_owner_meth: 1, default: 0), "mx_owner_meth signature");

typedef struct {
    mx_meth read;
    mx_owner_meth read_owner;
} counter_methods;

static const counter_methods methods = { read_value, read_owner };

static const void *lookup(mx_erased *ptr, mx_tag tag) {
    if (!mx_tag_eq(ptr->base->concrete_tag, mx_tag_new(7, 11)))
        return NULL;
    return mx_tag_eq(tag, mx_tag_new(17, 29)) ? &methods : NULL;
}

static const mx_base_vtable base = {
    .drop = release,
    .concrete_tag = { 7, 11 },
    .query = lookup,
    .data_offset = offsetof(counter, value)
};

SEXP probe_mx_abi(void) {
    wrap_fn wrap = (wrap_fn)R_GetCCallable("miniextendr", "mx_wrap");
    get_fn get = (get_fn)R_GetCCallable("miniextendr", "mx_get");
    query_fn query = (query_fn)R_GetCCallable("miniextendr", "mx_query");

    counter *object = R_Calloc(1, counter);
    object->header.base = &base;
    object->value = 42;
    SEXP owner = PROTECT(wrap(&object->header));
    SEXP foreign = PROTECT(R_MakeExternalPtr(object, R_NilValue, R_NilValue));
    mx_erased *erased = get(owner);
    if (erased != &object->header || get(R_NilValue) || get(foreign))
        Rf_error("mx_get failed to distinguish the wrapped object");
    const counter_methods *table = query(owner, mx_tag_new(17, 29));
    if (table != &methods ||
        query(owner, mx_tag_new(17, 30)) != NULL ||
        query(owner, mx_tag_new(18, 29)) != NULL)
        Rf_error("mx_query failed to match both halves of the tag");

    void *data = (char *)erased + erased->base->data_offset;
    SEXP argv[] = { owner };
    if (table->read(data, 1, argv) != owner ||
        table->read_owner(data, owner, 1, argv) != owner)
        Rf_error("trait method dispatch returned the wrong object");
    UNPROTECT(2);
    return R_NilValue;
}

SEXP probe_mx_drops(void) {
    return Rf_ScalarInteger(drops);
}
