"""List the rpkg files shared by the standalone and monorepo R scaffolds."""

from pathlib import Path

PACKAGE = Path("rpkg")
TEMPLATES = Path("minirextendr/inst/templates")
LAYOUTS = (Path("rpkg"), Path("monorepo/rpkg"))


def package_sources():
    # Build helpers originate in the example package. Include a new script
    # even before either template copy exists, so check can detect the drift.
    helpers = {
        path.relative_to(PACKAGE): path
        for path in (PACKAGE / "tools").rglob("*.R") if path.is_file()
    }
    sources = {}
    # Installed C headers live one level below the top-level scaffold files.
    header = PACKAGE / "inst/include/mx_abi.h"
    if header.is_file():
        sources[Path("inst_include/mx_abi.h")] = header
    for layout in LAYOUTS:
        for copy in (TEMPLATES / layout / "tools").rglob("*.R"):
            if copy.relative_to(TEMPLATES / layout) not in helpers:
                raise SystemExit(f"{copy}: no source in rpkg/tools (check for a renamed or removed helper)")
        for template in (TEMPLATES / layout).glob("*"):
            if not template.is_file():
                continue
            name = template.name
            if name in ("Rbuildignore", "gitignore", "gitattributes"):
                source = PACKAGE / ("." + name)
            elif name == "build.rs":
                source = PACKAGE / "src/rust/build.rs"
            elif (PACKAGE / name).is_file():
                source = PACKAGE / name
            else:
                source = PACKAGE / "src" / name
            if source.is_file():
                sources[Path(name)] = source
    return sources | helpers


def main():
    print("# Generated from rpkg and the scaffold layouts by just templates-sources.")
    sources = package_sources()
    for layout in LAYOUTS:
        for relative, source in sorted(sources.items()):
            print(f"{(layout / relative).as_posix()}\t{source.as_posix()}")
    # use_rayon() copies this optional module into either layout.
    controls = PACKAGE / "src/rust/thread_control.rs"
    if controls.is_file() or (TEMPLATES / controls.name).is_file():
        print(f"{controls.name}\t{controls.as_posix()}")
    if (TEMPLATES / "monorepo/gitattributes").is_file():
        print("monorepo/gitattributes\trpkg/.gitattributes")


if __name__ == "__main__":
    main()
