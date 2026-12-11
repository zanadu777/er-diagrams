use std::{env, fs, path::{Path, PathBuf}};

fn sources(directory: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = fs::read_dir(directory).expect("native source directory")
        .map(|entry| entry.expect("native source entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "cxx"))
        .collect();
    files.sort();
    files
}

fn main() {
    println!("cargo:rerun-if-changed=vendor");
    println!("cargo:rerun-if-changed=src\\host.cxx");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    for archive in ["scintilla570.zip", "lexilla560.zip"] {
        let file = fs::File::open(Path::new("vendor").join(archive)).expect("bundled upstream source archive");
        zip::ZipArchive::new(file).expect("valid upstream source archive")
            .extract(&out).expect("extract bundled native sources");
    }
    let scintilla = out.join("scintilla");
    let lexilla = out.join("lexilla");
    let mut constants = String::new();
    for header in [scintilla.join("include").join("Scintilla.h"), lexilla.join("include").join("SciLexer.h")] {
        for line in fs::read_to_string(header).expect("native constants header").lines() {
            let mut words = line.split_whitespace();
            if words.next() != Some("#define") { continue; }
            let (Some(name), Some(value)) = (words.next(), words.next()) else { continue; };
            let number = value.strip_prefix("0x").map_or_else(
                || value.parse::<u32>(), |digits| u32::from_str_radix(digits, 16));
            if let Ok(number) = number {
                constants.push_str(&format!("pub const {name}: u32 = {number};\n"));
            }
        }
    }
    fs::write(out.join("constants.rs"), constants).expect("write native constants");
    let mut build = cc::Build::new();
    build.cpp(true).std("c++20").opt_level(2).warnings(false)
        .flag_if_supported("/EHsc").flag_if_supported("/utf-8")
        .define("STATIC_BUILD", None)
        .include(scintilla.join("include")).include(scintilla.join("src"))
        .include(lexilla.join("include")).include(lexilla.join("lexlib"))
        .files(sources(&scintilla.join("src")))
        .files(sources(&lexilla.join("lexlib")))
        .file(lexilla.join("lexers").join("LexSQL.cxx"))
        .file("src\\host.cxx");
    for source in ["PlatWin.cxx", "ScintillaWin.cxx", "HanjaDic.cxx", "ListBox.cxx", "SurfaceGDI.cxx", "SurfaceD2D.cxx"] {
        build.file(scintilla.join("win32").join(source));
    }
    build.compile("er_scintilla");
    for library in ["imm32", "ole32", "oleaut32", "uuid", "gdi32", "user32", "advapi32", "comctl32"] {
        println!("cargo:rustc-link-lib={library}");
    }
}
