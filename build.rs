use std::{env, fs, path::Path};

fn copy_tree(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            let source_meta = entry.metadata()?;
            let unchanged = fs::metadata(&target).is_ok_and(|meta| meta.len() == source_meta.len())
                && fs::read(entry.path()).ok().zip(fs::read(&target).ok())
                    .is_some_and(|(source, existing)| source == existing);
            if !unchanged {
                fs::copy(entry.path(), target)?;
            }
        }
    }
    Ok(())
}

fn main() {
    println!("cargo:rerun-if-changed=vendor/spatialite/win-x64");
    println!("cargo:rerun-if-changed=vendor/firebird/5/win-x64");
    println!("cargo:rerun-if-changed=vendor/firebird/2.5/win-x64");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64") {
        return;
    }
    let out = env::var_os("OUT_DIR").expect("Cargo provides OUT_DIR");
    let profile = Path::new(&out).ancestors().nth(3).expect("Cargo profile directory");
    let source = Path::new("vendor").join("spatialite").join("win-x64");
    for destination in [profile.join("spatialite"), profile.join("deps").join("spatialite")] {
        copy_tree(&source, &destination).expect("Could not package SpatiaLite runtime");
    }
    for version in ["2.5", "5"] {
        let source = Path::new("vendor").join("firebird").join(version).join("win-x64");
        for destination in [profile.join("firebird").join(version), profile.join("deps").join("firebird").join(version)] {
            copy_tree(&source, &destination).expect("Could not package Firebird runtime");
        }
    }
}
