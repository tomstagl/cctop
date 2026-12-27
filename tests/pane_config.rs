//! The READMEs name the file `[pane] charts` and `[pane] motion` go into: the
//! binary must read the settings from there.

use std::path::Path;
use std::process::Command;

/// The path in backticks that ends in `config.toml`, in the paragraph with this bold heading.
fn named_file(doc: &str, heading: &str) -> String {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(doc)).unwrap();
    let start = format!("**{heading}**");
    let line = text
        .lines()
        .find(|l| l.starts_with(&start))
        .unwrap_or_else(|| panic!("{doc}: no paragraph headed {heading:?}"));
    line.split('`')
        .find(|s| s.ends_with("config.toml"))
        .unwrap_or_else(|| panic!("{doc}, {heading}: names no config.toml"))
        .to_string()
}

#[test]
fn the_settings_are_read_from_the_file_the_readmes_name() {
    let paragraphs = [
        ("README.md", "Which terminals show pictures."),
        ("README.md", "The pointer and motion."),
        ("plugin/README.md", "Pictures or cells."),
        ("plugin/README.md", "Motion."),
    ];
    for (i, (doc, heading)) in paragraphs.into_iter().enumerate() {
        let named = named_file(doc, heading);
        let home =
            std::env::temp_dir().join(format!("cctop-pane-config-{}-{i}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let file = home.join(named.strip_prefix("~/").expect("a path under the home"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "[pane]\ncharts = \"cells\"\nmotion = \"on\"\n").unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_cctop"))
            .args(["query", "config"])
            .env("HOME", &home)
            .env_remove("XDG_CONFIG_HOME")
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&home);
        let answer: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(
            answer["pane"],
            serde_json::json!({"charts": "cells", "motion": "on"}),
            "{doc}, {heading}: {named}"
        );
    }
}
