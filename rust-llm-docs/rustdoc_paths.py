"""Public paths shared by the API digest, type matrix and dependency audit."""

from collections import defaultdict


def reachable_items(data: dict) -> dict:
    """Map rustdoc IDs to public paths relative to this crate.

    Follow named re-exports (including renamed modules) and local globs.
    Record the use itself as well as its target, even when an external
    target has only a paths entry. A pub item in a private module needs
    an actual export to be reachable with --document-private-items.
    """
    index = data["index"]
    found = defaultdict(set)

    def walk(mod_id, prefix, ancestors):
        if mod_id in ancestors:
            return
        module = index[str(mod_id)]["inner"]["module"]
        for cid in module["items"]:
            child = index.get(str(cid))
            if not child or child.get("visibility") != "public":
                continue
            use = child["inner"].get("use")
            if use:
                glob = use["is_glob"]
                name = "*" if glob else use["name"]
                found[cid].add(prefix + (name,))
                target = use.get("id")
                if target is None or name == "_":
                    continue
                path = prefix if glob else prefix + (name,)
                if not glob:
                    found[target].add(path)
            else:
                target = cid
                path = prefix + (child["name"],)
                found[target].add(path)
            item = index.get(str(target))
            if item and item["crate_id"] == 0 and "module" in item["inner"]:
                walk(target, path, ancestors | {mod_id})

    walk(data["root"], (), set())
    return found


def canonical_path(data: dict, item_id, public_paths: set) -> tuple:
    """Prefer a reachable definition, then the shortest public alias."""
    definition = tuple(data["paths"].get(str(item_id), {}).get("path", [])[1:])
    if definition in public_paths:
        return definition
    return min(public_paths, key=lambda p: (len(p), p))
