use std::path::Path;

#[test]
fn model_modules_have_at_most_one_struct_per_file() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    for module in ["models", "diagram"] {
        let directory = workspace.join("src").join(module);
        assert!(directory.join("mod.rs").is_file());
        assert!(!workspace.join("src").join(format!("{module}.rs")).exists());
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|extension| extension == "rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                let structs = source
                    .lines()
                    .filter(|line| {
                        let line = line.trim_start();
                        !line.starts_with("//")
                            && line.split_whitespace().any(|word| word == "struct")
                    })
                    .count();
                assert!(structs <= 1, "Multiple structs in {}", path.display());
            }
        }
    }
}

#[test]
fn production_crates_do_not_contain_tests_or_test_helpers() {
    fn inspect(directory: &Path) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                assert_ne!(path.file_name().unwrap(), "tests", "{}", path.display());
                inspect(&path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let name = path.file_stem().unwrap().to_string_lossy();
                assert!(
                    name != "tests" && !name.ends_with("_tests"),
                    "Test source in production crate: {}",
                    path.display()
                );
                let source = std::fs::read_to_string(&path).unwrap();
                assert!(
                    !source.contains("#[test]") && !source.contains("#[cfg(test)]"),
                    "Test code in production crate: {}",
                    path.display()
                );
            }
        }
    }

    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    assert!(!workspace.join("tests").exists());
    assert!(
        !workspace
            .join("crates")
            .join("logical-grid")
            .join("tests")
            .exists()
    );
    inspect(&workspace.join("src"));
    inspect(&workspace.join("crates").join("logical-grid").join("src"));
}
