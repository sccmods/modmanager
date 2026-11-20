// Exe icon: resource id 1, which gpui loads for the window too.
// The string table (lang\manager.lang) and the picker's flags (assets\flags\*.svg) go in deflated.
use std::io::Write;
use std::path::Path;

fn deflate(from: &Path, to: &Path) {
    let data = std::fs::read(from).unwrap_or_else(|e| panic!("{}: {e}", from.display()));
    let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(&data).unwrap();
    std::fs::write(to, z.finish().unwrap()).unwrap();
    println!("cargo:rerun-if-changed={}", from.display());
}

fn main() {
    embed_resource::compile_for("app.rc", ["SCCModManager"], embed_resource::NONE).manifest_optional().unwrap();
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    deflate(Path::new("lang/manager.lang"), &out.join("manager.lang.z"));
    let mut list = String::from("pub static FLAGS: &[(&str, &[u8])] = &[\n");
    let mut flags: Vec<_> = std::fs::read_dir("assets/flags").unwrap().flatten().map(|e| e.path()).collect();
    flags.sort();
    for f in flags.iter().filter(|f| f.extension().is_some_and(|x| x == "svg")) {
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let z = out.join(format!("flag-{name}.svg.z"));
        deflate(f, &z);
        list += &format!("    ({name:?}, include_bytes!({:?})),\n", z.display().to_string());
    }
    list += "];\n";
    std::fs::write(out.join("flags.rs"), list).unwrap();
    println!("cargo:rerun-if-changed=assets/flags");
}
