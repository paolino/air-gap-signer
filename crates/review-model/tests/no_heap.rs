//! The model allocates nothing: building a review, every press of every
//! scenario, and drawing every screen, counted by the global allocator.
//! The count is shown able to see an allocation first.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use review_model::walk::{every_scenario, Observer, Scenario, Step};
use review_model::{state_bytes, Outcome, Review, RowMarks, Screen, ScreenKind, UnreadPage};

struct Counting;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    // Per thread: the tests run in parallel, and only this thread's
    // allocations are the subject's.
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            ALLOCATIONS.with(|a| a.set(a.get() + 1));
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Allocations made by `f` on this thread.
fn allocations(f: impl FnOnce()) -> u64 {
    let before = ALLOCATIONS.with(Cell::get);
    COUNTING.with(|c| c.set(true));
    f();
    COUNTING.with(|c| c.set(false));
    ALLOCATIONS.with(Cell::get) - before
}

/// Draws every screen into a fixed buffer, as a display without a heap
/// would; `keep` makes it keep each screen in a `Vec` instead.
struct Draw {
    buffer: [u8; 8192],
    used: usize,
    steps: u64,
    keep: Option<Vec<String>>,
}

impl Screen for Draw {
    fn begin(&mut self, _: ScreenKind) {
        self.used = 0;
    }
    fn begin_row(&mut self, _: RowMarks) {}
    fn text(&mut self, piece: &str) {
        let end = (self.used + piece.len()).min(self.buffer.len());
        self.buffer[self.used..end].copy_from_slice(&piece.as_bytes()[..end - self.used]);
        self.used = end;
        if let Some(kept) = &mut self.keep {
            kept.push(piece.to_string());
        }
    }
    fn end_row(&mut self) {}
}

impl Observer for Draw {
    fn start(&mut self, _: Scenario) {}
    fn after(&mut self, review: &Review, _: Step, _: Outcome, unread: Option<&UnreadPage>) {
        self.steps += 1;
        match unread {
            Some(page) => review.unread_view(page, self),
            None => review.view(self),
        }
    }
}

fn texts() -> Vec<String> {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../interpreters/cardano-tx/tests/fixtures"
    );
    let mut texts: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "cbor"))
        .map(|p| cardano_tx::describe(&std::fs::read(p).unwrap()).unwrap())
        .collect();
    texts.push(format!(
        r#"{{"top":[1,"two",{{"three":"{}"}}],"deep":{}"x"{}}}"#,
        "3".repeat(300),
        "[".repeat(100),
        "]".repeat(100)
    ));
    texts
}

fn run(text: &str, keep: bool) -> (u64, u64) {
    let mut bits = vec![0u8; state_bytes(text.len())];
    let mut draw = Draw {
        buffer: [0; 8192],
        used: 0,
        steps: 0,
        keep: keep.then(|| Vec::with_capacity(0)),
    };
    let mut result = Ok(Default::default());
    let count = allocations(|| {
        result = every_scenario(
            text,
            22,
            11,
            &mut bits,
            7,
            review_model::walk::Limits {
                random_events: 1_000,
                guided_pages: u32::MAX,
            },
            &mut draw,
        );
    });
    let tally = result.unwrap_or_else(|e| panic!("refused: {e}"));
    assert_eq!(tally.steps, draw.steps);
    (count, draw.steps)
}

#[test]
fn the_count_sees_a_screen_that_allocates() {
    let (count, steps) = run(&texts()[0], true);
    assert!(steps > 100, "only {steps} steps");
    assert!(
        count > 0,
        "a screen keeping its pieces in a Vec allocated nothing"
    );
}

#[test]
fn building_pressing_and_drawing_allocate_nothing() {
    for text in texts() {
        let (count, steps) = run(&text, false);
        assert!(steps > 100, "only {steps} steps");
        assert_eq!(count, 0, "{count} allocations over {steps} steps");
    }
}
