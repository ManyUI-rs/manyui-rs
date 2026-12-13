//! Installer condition 1 (MUI-038), enforced: what Installer links never
//! depends on `manyui-app`, not even behind a feature.

use std::path::Path;
use std::process::Command;

#[test]
fn installer_crates_never_depend_on_manyui_app() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for krate in ["manyui-core", "manyui-cli", "manyui-tui", "manyui-json"] {
        let output = Command::new(env!("CARGO"))
            .current_dir(&workspace)
            .args([
                "tree",
                "--offline",
                "--locked",
                "--all-features",
                "--edges",
                "normal,build",
                "--prefix",
                "none",
                "--package",
                krate,
            ])
            .output()
            .expect("cargo runs");
        assert!(
            output.status.success(),
            "cargo tree -p {krate}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let tree = String::from_utf8_lossy(&output.stdout);
        assert!(tree.contains(krate), "{krate} is listed");
        assert!(
            !tree.lines().any(|line| line.starts_with("manyui-app ")),
            "{krate} depends on manyui-app:\n{tree}"
        );
    }
}
