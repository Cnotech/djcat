use std::{env, fs, io::ErrorKind, path::PathBuf};

fn main() -> std::io::Result<()> {
    let dist = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("frontend/dist");
    println!("cargo:rerun-if-changed=frontend/dist");
    let index = dist.join("index.html");
    let mut assets = Vec::new();
    let shell = if index.try_exists()? {
        for file in fs::read_dir(dist.join("assets"))? {
            let file = file?;
            if file.file_type()?.is_file() {
                assets.push((file.file_name(), file.path()));
            }
        }
        if assets.is_empty() {
            return Err(std::io::Error::new(
                ErrorKind::InvalidData,
                "empty frontend build",
            ));
        }
        format!("Some(include_str!({index:?}))")
    } else {
        "None".into()
    };
    assets.sort();
    let mut entries = String::new();
    for (name, path) in assets {
        entries.push_str(&format!("    ({name:?}, include_bytes!({path:?})),\n"));
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("frontend.rs");
    fs::write(
        output,
        format!(
            "const INDEX: Option<&str> = {shell};\nconst ASSETS: &[(&str, &[u8])] = &[\n{entries}];\n"
        ),
    )
}
