//! The repo's shipped film stocks, embedded at build time: every
//! `.json` file under `assets/negative-stocks/`, as a file name and
//! its contents. A build from a tree without that directory ships
//! none, so a source tarball without the assets still builds.

use std::fs;
use std::path::PathBuf;

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/negative-stocks");
    println!("cargo:rerun-if-changed={}", dir.display());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut out = String::from("pub static REPO_STOCKS: &[(&str, &str)] = &[\n");
    if let Ok(entries) = fs::read_dir(&dir) {
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        paths.sort();
        for path in paths {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let contents = fs::read_to_string(&path).unwrap_or_default();
            out.push_str(&format!("({name:?}, {contents:?}),\n"));
        }
    }
    out.push_str("];\n");
    fs::write(out_dir.join("repo_stocks.rs"), out).unwrap();
}
