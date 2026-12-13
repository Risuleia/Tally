use std::env;
use std::fs;
use std::path::Path;

fn main() {
    let dir = Path::new("assets/icons");
    println!("cargo:rerun-if-changed={}", dir.display());

    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("missing assets/icons directory")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if path.extension()?.to_str()? == "svg" {
                println!("cargo:rerun-if-changed={}", path.display());
                Some(path.file_name()?.to_str()?.to_owned())
            } else {
                None
            }
        })
        .collect();
    names.sort();

    let mut out = String::from("pub static ALL: &[(&str, &[u8])] = &[\n");
    for name in &names {
        let abs = fs::canonicalize(dir.join(name)).expect("canonicalize icon");
        out.push_str(&format!("    (\"icons/{name}\", include_bytes!({:?})),\n", abs));
    }
    out.push_str("];\n");

    let dest = Path::new(&env::var("OUT_DIR").unwrap()).join("icons_gen.rs");
    fs::write(dest, out).expect("write icons_gen.rs");
}
