//! How much fuel the Raspberry Pi's sandbox spends reviewing each
//! transaction: the same calls `signer_core::wasm_sandbox` makes (`alloc`,
//! the copy, `interpret`, and `interpret_error` after a refusal), in an
//! engine configured like the sandbox's but given far more fuel than the
//! sandbox, so that the count does not stop at the limit.
//!
//! `wasm-fuel <module.wasm> <tx.cbor>...` prints, per file,
//! `name=<file stem> bytes=<size> fuel=<used> measured=<end> sandbox=<outcome>
//! ms=<time>`. The end is `complete`, or the trap that stopped the measuring
//! run before the calls returned (`trap:StackOverflow`): the fuel is then
//! what was spent up to it. The outcome is what the signer's own sandbox
//! does with the file (`reviewed`, `refused`, or `exhausted`: all fuel
//! consumed) and the time is how long that call took on this host. Fuel
//! counts WebAssembly instructions, so the fuel is the Pi's on any host;
//! the time is not.
//!
//! The two runs check each other: a file that needs more than
//! `FUEL_LIMIT` must be `exhausted` in the sandbox, and one that needs no
//! more must not be. Any disagreement ends the run with exit status 1.

use signer_core::wasm_sandbox::{Sandbox, SandboxError, FUEL_LIMIT};
use std::path::Path;
use std::time::Instant;
use std::{env, fs, process};
use wasmtime::{Config, Engine, Instance, Linker, Module, Store, Trap};

/// Fuel given to the measuring run: a thousand times the sandbox's.
const MEASURING_FUEL: u64 = FUEL_LIMIT * 1000;

/// Fuel the module spends on one payload, as the sandbox calls it, and
/// how the calls ended: `complete`, or the trap that stopped them (a
/// stack overflow, say), in which case the fuel is what was spent up to it.
fn fuel_used(engine: &Engine, module: &Module, payload: &[u8]) -> (u64, String) {
    let mut store = Store::new(engine, ());
    store.set_fuel(MEASURING_FUEL).expect("fuel is enabled");
    let instance = Linker::new(engine)
        .instantiate(&mut store, module)
        .expect("instantiable module");
    let ended = match run(&mut store, &instance, payload) {
        Ok(()) => "complete".to_string(),
        Err(e) => match e.downcast_ref::<Trap>() {
            Some(Trap::OutOfFuel) => panic!("more than {MEASURING_FUEL} fuel"),
            Some(trap) => format!("trap:{trap:?}"),
            None => format!("error:{e}"),
        },
    };
    let fuel = MEASURING_FUEL - store.get_fuel().expect("fuel is enabled");
    (fuel, ended)
}

fn run(store: &mut Store<()>, instance: &Instance, payload: &[u8]) -> wasmtime::Result<()> {
    let memory = instance
        .get_memory(&mut *store, "memory")
        .expect("memory export");
    let alloc = instance.get_typed_func::<i32, i32>(&mut *store, "alloc")?;
    let ptr = alloc.call(&mut *store, payload.len() as i32)?;
    let start = ptr as usize;
    memory.data_mut(&mut *store)[start..start + payload.len()].copy_from_slice(payload);
    let interpret = instance.get_typed_func::<(i32, i32), i32>(&mut *store, "interpret")?;
    if interpret.call(&mut *store, (ptr, payload.len() as i32))? == 0 {
        if let Ok(reason) = instance.get_typed_func::<(), i32>(&mut *store, "interpret_error") {
            reason.call(&mut *store, ())?;
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some((wasm, txs)) = args.split_first() else {
        eprintln!("usage: wasm-fuel <module.wasm> <tx.cbor>...");
        process::exit(2);
    };
    let wasm = fs::read(wasm).expect("readable WASM module");
    let mut config = Config::new();
    config.consume_fuel(true);
    config.max_wasm_stack(512 * 1024); // as the sandbox
    let engine = Engine::new(&config).expect("engine");
    let module = Module::new(&engine, &wasm).expect("loadable module");
    let sandbox = Sandbox::new().expect("sandbox");
    let sandboxed = sandbox.load_module(&wasm).expect("loadable module");
    let mut disagreements = 0;
    for path in txs {
        let name = Path::new(path).file_stem().unwrap().to_string_lossy();
        let cbor = fs::read(path).expect("readable transaction");
        let (fuel, ended) = fuel_used(&engine, &module, &cbor);
        let started = Instant::now();
        let result = sandboxed.interpret(&cbor);
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        let outcome = match result {
            Ok(_) => "reviewed",
            Err(SandboxError::Engine(e))
                if matches!(e.downcast_ref::<Trap>(), Some(Trap::OutOfFuel)) =>
            {
                "exhausted"
            }
            Err(_) => "refused",
        };
        if (fuel > FUEL_LIMIT) != (outcome == "exhausted") {
            eprintln!("{name}: {fuel} fuel measured, but the sandbox says {outcome}");
            disagreements += 1;
        }
        println!(
            "name={name} bytes={} fuel={fuel} measured={ended} sandbox={outcome} ms={ms:.1}",
            cbor.len()
        );
    }
    if disagreements > 0 {
        process::exit(1);
    }
}
