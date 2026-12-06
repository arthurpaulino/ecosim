use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn collect_files(dir: &Path, extension: &str, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read engine input directory") {
        let path = entry.expect("read source entry").path();
        if path.is_dir() {
            collect_files(&path, extension, files);
        } else if path.extension().is_some_and(|ext| ext == extension) {
            files.push(path);
        }
    }
}

fn main() {
    for path in ["build.rs", "Cargo.toml", "src"] {
        println!("cargo:rerun-if-changed={path}");
    }
    let mut files = vec![PathBuf::from("build.rs"), PathBuf::from("Cargo.toml")];
    // Replay uses the source fingerprint to distinguish an inconsistent record
    // from a different build.
    collect_files(Path::new("src"), "rs", &mut files);
    files.sort();
    let mut source = Sha256::new();
    for file in files {
        let name = file.to_string_lossy().replace('\\', "/");
        let bytes = fs::read(file).expect("read engine source");
        source.update((name.len() as u64).to_le_bytes());
        source.update(name.as_bytes());
        source.update((bytes.len() as u64).to_le_bytes());
        source.update(bytes);
    }
    println!(
        "cargo:rustc-env=ECOSIM_ENGINE_SOURCE={:x}",
        source.finalize()
    );

    let compiler = Command::new(env::var_os("RUSTC").expect("Cargo compiler"))
        .arg("-vV")
        .output()
        .expect("query compiler identity");
    assert!(compiler.status.success(), "compiler identity query failed");
    let version = String::from_utf8(compiler.stdout).expect("compiler identity UTF-8");
    println!(
        "cargo:rustc-env=ECOSIM_RUSTC={}",
        version.lines().collect::<Vec<_>>().join(" | ")
    );
    for (key, source) in [
        ("ECOSIM_TARGET", "TARGET"),
        ("ECOSIM_PROFILE", "PROFILE"),
        ("ECOSIM_OPT_LEVEL", "OPT_LEVEL"),
    ] {
        println!(
            "cargo:rustc-env={key}={}",
            env::var(source).expect("Cargo build setting")
        );
    }
    println!(
        "cargo:rustc-env=ECOSIM_TARGET_FEATURES={}",
        env::var("CARGO_CFG_TARGET_FEATURE").unwrap_or_default()
    );
    println!("cargo:rerun-if-env-changed=CARGO_ENCODED_RUSTFLAGS");
    println!(
        "cargo:rustc-env=ECOSIM_RUSTFLAGS_SHA256={:x}",
        Sha256::digest(
            env::var("CARGO_ENCODED_RUSTFLAGS")
                .unwrap_or_default()
                .as_bytes()
        )
    );
}
