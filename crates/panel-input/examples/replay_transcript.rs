//! The host's transcript of every trace, in the order the board's replay
//! image prints them: what `compare-replay.sh` compares the board with.
use panel_input::lines::Source;
use panel_input::replay::{each_trace, replay, Feed, NoPanel, Quiet, Setting, SAMPLE_REVIEW};
use review_model::state_bytes;

fn main() {
    let setting = Setting {
        review: SAMPLE_REVIEW,
        cols: review_display::COLS,
        rows: review_display::ROWS,
        feed: Feed::Changes,
    };
    let mut bits = vec![0; state_bytes(SAMPLE_REVIEW.len())];
    let mut lines = 0;
    each_trace(|trace| {
        let mut source = Source::new(trace.replayed(), 0, 0);
        let mut out = String::new();
        replay(
            trace,
            &mut source,
            &setting,
            &mut bits,
            &mut NoPanel,
            &mut Quiet,
            &mut out,
        )
        .expect("a transcript line");
        print!("{out}");
        lines += 1;
    })
    .expect("every trace file parses");
    eprintln!("{lines} traces");
}
