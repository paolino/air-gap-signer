//! Put memory.x where the cortex-m-rt linker script finds it, and compile
//! in the transactions listed in inputs.txt (the same list the comparison
//! with the Raspberry Pi reads), or in the list `STM32_DECODER_INPUTS`
//! names: the measurements of transactions expected to stop the firmware
//! use their own lists, so that the product image always runs to the end.
//! The demo shows the transaction `STM32_KIT_DEMO` names, or
//! `0a0f9d4c3b15` when the list holds it, or the list's first; with
//! `STM32_KIT_PIN` set, it first runs the PIN practice trial.

use std::{env, fs, path::PathBuf};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::copy("memory.x", out.join("memory.x")).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rerun-if-changed=memory.x");
    println!("cargo:rerun-if-env-changed=STM32_DECODER_INPUTS");
    println!("cargo:rerun-if-env-changed=STM32_KIT_DEMO");
    println!("cargo:rerun-if-env-changed=STM32_KIT_PIN");
    let list = env::var("STM32_DECODER_INPUTS").unwrap_or_else(|_| "inputs.txt".into());
    println!("cargo:rerun-if-changed={list}");

    let repo = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let mut table = String::from("static INPUTS: &[(&str, &[u8])] = &[\n");
    let mut names = Vec::new();
    for line in fs::read_to_string(&list)
        .unwrap_or_else(|e| panic!("{list}: {e}"))
        .lines()
    {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [name, path, _expectation] = fields[..] else {
            panic!("{list}: expected `<name> <path> <expectation>`, got `{line}`");
        };
        let path = repo
            .join(path)
            .canonicalize()
            .unwrap_or_else(|e| panic!("{path}: {e}"));
        println!("cargo:rerun-if-changed={}", path.display());
        table.push_str(&format!(
            "    ({name:?}, include_bytes!({:?})),\n",
            path.display().to_string()
        ));
        names.push(name.to_string());
    }
    assert!(!names.is_empty(), "{list} lists no transaction");
    table.push_str("];\n");
    fs::write(out.join("inputs.rs"), table).unwrap();

    let listed = |name: &str| names.iter().any(|n| n == name);
    let demo = match env::var("STM32_KIT_DEMO") {
        Ok(name) => {
            assert!(
                listed(&name),
                "STM32_KIT_DEMO={name}: no such transaction in {list}"
            );
            name
        }
        Err(_) if listed("0a0f9d4c3b15") => "0a0f9d4c3b15".into(),
        Err(_) => names[0].clone(),
    };
    fs::write(
        out.join("demo.rs"),
        format!(
            "static DEMO: &str = {demo:?};\nstatic PIN_TRIAL: bool = {};\n",
            env::var_os("STM32_KIT_PIN").is_some()
        ),
    )
    .unwrap();
}
