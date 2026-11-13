// Exe icon: resource id 1, which gpui loads for the window too.
fn main() {
    embed_resource::compile_for("app.rc", ["SCCModManager"], embed_resource::NONE).manifest_optional().unwrap();
}
