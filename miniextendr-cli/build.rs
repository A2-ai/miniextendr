use std::io::{self, Write};
use std::path::Path;
use std::{env, fs};

fn embed(dir: &Path, root: &Path, out: &mut fs::File) -> io::Result<()> {
    let mut entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            embed(&path, root, out)?;
        } else {
            let key = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            writeln!(out, "({key:?}, include_str!({path:?})),")?;
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../minirextendr/inst");
    let mut out =
        fs::File::create(Path::new(&env::var_os("OUT_DIR").unwrap()).join("templates.rs"))?;
    writeln!(out, "&[")?;
    for directory in ["templates", "scripts"] {
        let dir = root.join(directory);
        println!("cargo::rerun-if-changed={}", dir.display());
        embed(&dir, &root, &mut out)?;
    }
    writeln!(out, "]")
}
