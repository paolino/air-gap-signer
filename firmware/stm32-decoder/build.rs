//! Put memory.x where the cortex-m-rt linker script finds it, and compile
//! in the transactions listed in inputs.txt (the same list the comparison
//! with the Raspberry Pi reads), or in the list `STM32_DECODER_INPUTS`
//! names: the measurements of transactions expected to stop the firmware
//! use their own lists, so that the product image always runs to the end.

use std::{env, fs, path::PathBuf};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::copy("memory.x", out.join("memory.x")).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rerun-if-changed=memory.x");
    println!("cargo:rerun-if-env-changed=STM32_DECODER_INPUTS");
    let list = env::var("STM32_DECODER_INPUTS").unwrap_or_else(|_| "inputs.txt".into());
    println!("cargo:rerun-if-changed={list}");

    let repo = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let mut table = String::from("static INPUTS: &[(&str, &[u8])] = &[\n");
    let mut count = 0;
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
        count += 1;
    }
    assert!(count > 0, "{list} lists no transaction");
    table.push_str("];\n");
    fs::write(out.join("inputs.rs"), table).unwrap();
}
