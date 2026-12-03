use std::{env, fs, path::PathBuf};

fn main() {
    tauri_build::build();

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // Tauri's generated VERSIONINFO escapes apostrophes for Rust strings.
    // Windows RC preserves that backslash in a double-quoted resource value.
    let resource = PathBuf::from(env::var_os("OUT_DIR").expect("missing OUT_DIR"))
        .join("resource.rc");
    let original = fs::read_to_string(&resource).expect("read Tauri resource script");
    let mut corrected = String::with_capacity(original.len());
    for line in original.split_inclusive('\n') {
        if line.trim_start().starts_with("VALUE ") {
            corrected.push_str(&line.replace(r"\'", "'"));
        } else {
            corrected.push_str(line);
        }
    }
    if original != corrected {
        fs::write(&resource, corrected).expect("write Tauri resource script");
        // Replace the generated resource that Tauri has already passed to the linker.
        embed_resource::compile_for(&resource, [] as [&str; 0], embed_resource::NONE)
            .manifest_required()
            .expect("compile corrected Windows resource");
    }
}
