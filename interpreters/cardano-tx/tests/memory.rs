//! The decoder allocates nothing: memory is the workspace, the stack and
//! the sink, whatever the transaction holds. A counting allocator sees
//! every allocation of this test binary; the test runs alone in it.

mod cases;
mod oracle;

use cardano_tx::{check, write, Full, Sink, Workspace};
use std::alloc::{GlobalAlloc, Layout, System};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Counting;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// A sink over a buffer allocated beforehand.
struct Buffer {
    bytes: Vec<u8>,
    len: usize,
}

impl Sink for Buffer {
    fn write(&mut self, text: &str) -> Result<(), Full> {
        let end = self.len + text.len();
        self.bytes
            .get_mut(self.len..end)
            .ok_or(Full)?
            .copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// The review, and how many allocations checking and writing it took.
fn review_counting(cbor: &[u8], ws: &mut Workspace) -> (Option<String>, usize) {
    let mut sink = Buffer {
        bytes: vec![0; 128 * 1024],
        len: 0,
    };
    let before = ALLOCATIONS.load(Relaxed);
    let shown = check(cbor, ws)
        .ok()
        .map(|checked| write(cbor, &checked, ws, &mut sink, None).is_ok());
    let count = ALLOCATIONS.load(Relaxed) - before;
    let text =
        (shown == Some(true)).then(|| String::from_utf8(sink.bytes[..sink.len].to_vec()).unwrap());
    (text, count)
}

#[test]
fn reviews_and_refusals_allocate_nothing() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut inputs: Vec<(String, Vec<u8>)> = Vec::new();
    for dir in [
        "interpreters/cardano-tx/tests/fixtures",
        "firmware/stm32-decoder/inputs",
        "hardware/stm32-measurements/decoder-footprint/inputs",
    ] {
        for e in fs::read_dir(root.join(dir)).unwrap().flatten() {
            if e.path().extension().is_some_and(|x| x == "cbor") {
                inputs.push((e.path().display().to_string(), fs::read(e.path()).unwrap()));
            }
        }
    }
    inputs.extend(cases::all());
    assert!(inputs.len() > 80, "{}", inputs.len());
    let mut ws = Box::new(Workspace::new());
    let mut reviewed = Vec::new();
    for (name, cbor) in &inputs {
        let (text, count) = review_counting(cbor, &mut ws);
        assert_eq!(count, 0, "{name}: {count} allocations");
        if let Some(text) = text {
            reviewed.push(name.clone());
            let today = std::panic::catch_unwind(|| oracle::describe(cbor));
            if let Ok(Ok(today)) = today {
                assert_eq!(text, today.to_string(), "{name}");
            }
        }
    }
    // What the ledger accepts is reviewed, so the zero counts are not those
    // of a decoder that refuses everything: the fixtures, the transactions
    // at the compact limit, every certificate kind and governance action.
    let must = |name: &str| {
        name.contains("tests/fixtures/")
            || name.contains("compact-limit-")
            || name.starts_with("certificate kind")
            || name.starts_with("governance action")
            || name == "every body field"
    };
    let wanted: Vec<_> = inputs.iter().map(|i| &i.0).filter(|n| must(n)).collect();
    assert_eq!(wanted.len(), 4 + 4 + 17 + 7 + 1);
    for name in wanted {
        assert!(reviewed.contains(name), "{name} not reviewed");
    }
    // Control: the counter sees an allocation.
    let before = ALLOCATIONS.load(Relaxed);
    let held = std::hint::black_box(vec![1u8; 10]);
    assert_eq!(ALLOCATIONS.load(Relaxed) - before, 1);
    drop(held);
}
