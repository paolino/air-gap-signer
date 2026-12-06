# One review model for the Pi and the STM32 controller

Status: design, for review before any code ([issue 71](https://github.com/paolino/air-gap-signer/issues/71)).
The STM32 controller must behave as the Pi signer does: the same review,
controls, confirmation and messages
([front board](https://github.com/paolino/air-gap-signer/blob/main/hardware/front-board/README.md)).
This is the first of five steps: 71 the review model, 72 the kit's
display, 73 controls and PIN, 74 confirm and sign, 75 the USB link.

## Who this is for

Whoever writes the kit's display driver (issue 72) or moves the session
onto the board (issues 73 and 74), and whoever reviews whether the Pi's
screens stayed the same.

## Today

```mermaid
flowchart LR
    wasm["interpreter output<br/>(JSON text)"] --> parse["serde_json::from_str<br/>(heap)"]
    preview["cardano_tx::conway_preview<br/>(serde_json Value)"] --> flat
    parse --> flat["display::json_to_lines<br/>flat lines with indents (heap)"]
    flat --> tree["review::Review::new<br/>rebuilds the tree from indents (heap)"]
    tree --> view["Review::view<br/>View: header + rows as Strings (heap)"]
    view --> hal["Display::show_review<br/>Pi framebuffer, simulator window"]
```

`crates/signer-core/src/display.rs` (121 lines) and `review.rs` (1,260
lines) hold the whole review: the tree, the cursor, the window, the
pages of a value, the collapsible groups, accepting a branch unread and
undoing it, and the guided reading the Sign mode starts. Every step
allocates. Callers: `signer-pi` (`flow.rs`, `key_trial/preprod.rs`,
`bin/demo.rs`), `signer-sim` (`flow.rs`), `signer-core`'s `session.rs`.

## Decisions

| Question | Chosen | Rejected | Why |
|---|---|---|---|
| Where the shared model ends | the review: its tree, cursor, window, pages, groups, accepting and undoing, guided reading, and the review's button handling | also the session (Review, Sign, Keys modes), the key menu, the button arming | the session holds keys and signatures through the `Signer` trait and the key menu holds slots: both are issue 74's, and they need the review only through `remaining`, the guided reading and the screen it draws, which this model exposes. The arming lives in `signer-pi/src/buttons.rs`, a property of the input hardware: issue 73 with `panel-input` |
| Where it lives | a new crate, `crates/review-model`: `no_std`, no dependencies, no `alloc` | making `signer-core` `no_std` behind a feature | `signer-core` also holds the WASM sandbox, backups, crypto and the signing spec, all `std`; a crate that does not link `alloc` cannot allocate, which makes "no heap" a property of the build, not only of a test |
| What it consumes | the review as JSON text, in a buffer the caller owns (`&str`) | events streamed from the decoder; re-running the decoder's review pass for each screen | the decoder already writes text through a sink and its largest review is bounded (`REVIEW_MAX`, 98,304 bytes); the Pi's WASM path already has text, and today parses it only to flatten it. Re-running the review pass costs up to 478 ms on the board for one press ([decoder](streaming-decoder.md#memory-and-time)). Events would need a second interface on the decoder, which this ticket does not own |
| What it keeps of the review | nothing but the text: positions into it, and three bits per entry | a tree of nodes; an index of entries | a tree or an index grows by a word or more per entry; the bits are the only state that the text cannot give back |
| What it yields | a screen, written through a sink: the header row, then each row's text in pieces with its marks (selected, pending, waived), or a value's page | a `View` of `String`s; a fixed array of rows | the decoder's own pattern ([Sinks](streaming-decoder.md#sinks)): the kit's driver draws rows as they come and needs no screen buffer; the Pi builds today's `View` from the same calls, so its drawing code does not change |
| Text the model refuses | exactly what `serde_json` refuses today, including its depth limit (127 nested arrays or objects; 128 refused, measured) | a different grammar | refusals stay the same on the Pi; the reason's wording does change (the model names the byte position and the rule) |

## The model

```mermaid
flowchart LR
    wasm["interpreter output<br/>(JSON text)"] --> new
    preview["Conway preview<br/>(text)"] --> new
    board["board: decoder writes into<br/>a 96 KiB text buffer"] --> new
    new["review_model::Review<br/>text + entry bits + path"] -->|"handle(ButtonEvent)"| new
    new -->|"view(&mut impl Screen)"| sink(("Screen"))
    sink --> pi["Pi and simulator:<br/>builds today's View"]
    sink --> kit["kit (issue 72):<br/>draws each row"]
    sink --> rtt["board (this ticket):<br/>prints the pages over RTT"]
```

```rust
pub fn state_bytes(text_len: usize) -> usize;      // bytes of entry bits for a text

impl<'t, 's> Review<'t, 's> {
    pub fn new(text: &'t str, cols: usize, rows: usize, bits: &'s mut [u8])
        -> Result<Self, ReviewError>;               // GridTooSmall, Empty, Malformed { at, reason }
    pub fn handle(&mut self, event: ButtonEvent) -> Outcome;
    pub fn view(&self, screen: &mut impl Screen);
    pub fn remaining(&self) -> usize;
    pub fn first_unread(&self) -> Option<UnreadPage>;  // the guided reading of Sign mode
    pub fn unread_view(&self, page: &UnreadPage, screen: &mut impl Screen);
    pub fn advance_unread(&mut self, page: UnreadPage) -> Option<UnreadPage>;
}

pub trait Screen {
    fn begin(&mut self, kind: ScreenKind);          // a level of the tree, or a value's page
    fn begin_row(&mut self, marks: RowMarks);       // the header first, then each row
    fn text(&mut self, piece: &str);                // a row comes in a few pieces
    fn end_row(&mut self);
}
```

`ButtonEvent`, `Outcome`, `MIN_COLS`, `MIN_ROWS` and `GROUP_MARK` move to
the new crate; `signer-core` and `signer-hal` re-export them, so their
users keep their imports.

**An entry is identified by its rank** in the text, counted in the order
the values appear (the top-level value is rank 0). The model reaches an
entry by scanning from its parent, so it always knows a rank and a byte
position together. Per entry it keeps three bits:

- *seen*: it has been on screen;
- *opened*: shown whole, or read to its last page (meaningful only for an
  entry too long for the narrowest row it can appear in, which the text
  gives back at any time);
- *accepted*: it is the top of a branch accepted unread with #5.

An entry is *covered* when it or an ancestor is accepted. Everything
today's `unseen`, `unopened` and `waived` vectors say is derived:
unseen = not seen and not covered; still cut = too long, not opened and
not covered; drawn as waived = covered. While an entry is covered its
bits do not change, so undoing an acceptance gives back exactly the
state from before it, which is what today's saved copy of the branch
does, with no copy.

The rest of the state is the path from the root to the level shown
(each step: the entry's position and rank, and the cursor and first row
on screen to go back to), the cursor and first row of the level shown,
the detail page, the count of accepted branches and the count of entries
still to show (kept up to date, so the header's "N left" does not need a
scan).

**What a row shows is computed from the text when it is drawn.** Keys
and values are unescaped and spelled out as today (`\u{hex}` for every
character outside printable ASCII, `\\` for a backslash, quotes around a
string that is empty or has blanks at either end, `[n items]` and `{}`
for empty lists and objects, list items `_i` below the top level).
Every character the model writes is then ASCII except `…` and `›`, so
widths are counted without decoding. Cutting a value in its middle
needs its length first: two scans of one string.

## Memory

With `L` the text's length in bytes and `D` = 127 the deepest nesting:

- **entries**: every value but the top-level one follows its own `[`,
  `,` or `:`, and is at least one byte itself, so a text of `L` bytes
  holds at most N = ⌊(L + 1) / 2⌋ entries;
- **entry bits**: `state_bytes(L)` = ⌈3N / 8⌉, a buffer the caller
  passes in;
- **the review itself**: the path, D steps of 16 bytes (2,032 B), and at
  most 128 B of other fields, checked at compile time;
- **stack**: no recursion (the depth limit makes every walk an explicit
  path); measured on the board;
- **heap**: none; the crate does not link `alloc`.

**On the board**, where the text is the decoder's review, `L` ≤
`REVIEW_MAX` = 98,304: the text buffer 98,304 B, the entry bits 18,432 B,
the review at most 2,160 B, and the stack measured. About 119 KB of the
640 KiB of RAM, besides the decoder's workspace (27,652 B). On the Pi
the same formula holds for any `L`; the Pi allocates the bits with a
`Vec` of `state_bytes(L)` bytes, outside the model.

## Time per button event

Each event costs at most a fixed number of scans over the text of the
level shown, plus the branch it accepts or undoes, so at most `k · L`
byte steps for a fixed `k`. Moving down within a level walks from the
cursor's known position; moving up, going back and entering a group scan
the level from its start (JSON cannot be read backwards). The
"pending" mark of each row on screen scans that row's branch; rows on
screen are siblings or their children, so together at most twice the
level. The board measures the slowest event on every input; the target
is under 100 ms for the largest review. If it is missed, the named
remedy is a fixed table of row positions for the level shown, not a
change of the model.

## What changes on screen, and what does not

Nothing changes for any review the decoder writes, on any button
sequence, with one exception that is a defect today:

1. **Undoing an accepted branch inside another accepted branch.**
   Today: accept `x` (a cut value) unread, accept its grand-parent `h`
   unread, undo `x`, then undo `h`: `x` counts as read although its value
   was never shown in full, the header says `done`, not `waived`, and
   Confirm approves. Measured at the base commit `2ca9ca8` with a probe
   test on `{"o": {"h": {"a": {"x": <61 chars>, "y": <61 chars>}}}}` at
   22 × 11, which becomes a regression test of the new model (output
   below). The new model gives `x` back as it was before it was
   accepted: still cut, still pending.

   ```text
   h accepted ("REVIEW        2 waived", …) remaining=0
   x undone   ("o›h             1 left", [… ("  x: Xxxxxxxx…xxxxxxxx", selected, pending, not waived) …])
   h undone   ("REVIEW          1 left", …) remaining=1      ← y only; x already counts as read
   final      ("REVIEW            done", …) remaining=0
   outcome Confirmed; x's value was never shown in full
   ```

Interpreter output that is not the decoder's (the WASM path accepts any
interpreter) can show three further differences, none reachable from
the Cardano decoder, whose review holds only strings and no repeated
key:

2. **Numbers are shown as written.** Today `serde_json` re-formats them
   (measured): `1.50` shows `1.5`, `1e2` shows `100.0`, `-0` shows
   `-0.0`, and `123456789012345678901` shows `1.2345678901234567e+20`,
   which drops digits. Integers within 64 bits look the same both ways.
3. **A repeated key shows every value, in order.** Today the last value
   replaces the first, in the first one's place (`{"a":"1","b":"2","a":"3"}`
   shows `a: 3`, `b: 2`).
4. **The wording of a refusal of malformed text** (the set refused is
   the same).

These need the parent's approval; each gets its own test.

## How "screens unchanged" is proved

**The oracle.** Today's `display.rs` and `review.rs`, moved unchanged
into `crates/review-model/tests/oracle/`, with `serde_json` as a
dev-dependency: the decoder's precedent (`interpreters/cardano-tx/tests/oracle`).
Comparing against live code, rather than against stored pages, lets
every input be driven through any number of button sequences.

**The inputs.** Every input of the decoder corpora: the firmware inputs
(53), the footprint inputs (21), the committed mainnet transactions
(201), the fixtures (4). Each is decoded by `cardano_tx::describe`; for
the fixtures also by `conway_preview`, the Pi's native path. Refused
inputs have no review and are counted as such.

**The grids.** 22 × 11 (the Pi: 240 × 240 at the 18-pixel font); the
kit's display is also 240 × 240, so with the same font issue 72 gets the
same grid, assumed here; 30 × 15 (the kit with an 8 × 16 bitmap font, in
case issue 72 chooses one); 16 × 4 (the smallest accepted); 80 × 48 (the
simulator).

**The walks**, the same for the oracle and the model, each step
comparing the outcome, `remaining`, and the whole screen (header, every
row's text, its selected, pending and waived marks):

- *every level*: on each row the cursor stops at, Open; a value is paged
  down to its last page and back up, then Back; a group is entered and
  walked the same way, then Back; then #5 twice (accept, undo) where the
  row is pending; held Up and Down to both ends and one wrapping press;
- *the guided reading*: `first_unread` and `advance_unread` until
  nothing is left;
- *random walks*: 1,000 events per input and grid from a fixed seed. A
  walk that undoes an accepted branch inside another accepted branch
  stops there (difference 1) and is counted.

**Refusals.** Every review text, truncated at every byte for texts up
to 2 KB and mutated at 1,000 seeded positions otherwise, plus hand-made
cases (depth 127 and 128, `1e400`, lone surrogates, control characters,
trailing characters): the model refuses exactly when `serde_json` does.

**No heap.** A test binary with a counting allocator builds the review,
runs the walks and draws every screen into a fixed buffer: 0
allocations. Shown able to fail first, with a screen sink that
allocates.

The equivalence test runs in the release profile (the oracle walks
levels of up to 4,029 rows). Its size goes in the report: inputs,
grids, events compared.

## On the board

The firmware (`firmware/stm32-decoder`) gets a text buffer sink of
`REVIEW_MAX` bytes for the decoder, the entry bits, and the same walks
as the host (the walk driver lives in the crate, behind a feature, so
both run the same sequence). Per input it prints over RTT the number of
screens, a blake2b-256 digest of all their text, and, for inputs whose
pages total under 64 KiB, the pages themselves; the host prints the same
with the model and the comparator diffs them. Measured per input: stack
high-water mark, heap allocations (0), the slowest event in cycles. The
inputs that do not fit one image go into a second one.

## Retiring the old path

Removed in the same change: `signer-core/src/display.rs`
(`json_to_lines`, `DisplayLine`, `render_text`) and `review.rs`, their
tests rewritten against the new crate (the same assertions, from JSON
text), and every `serde_json` parse made only to feed the review.

| Crate | Change |
|---|---|
| `crates/review-model` | new; workspace member |
| `signer-core` | `View` and `Row` move to `screen.rs` with the `Screen` sink that builds them; `session.rs` holds the new `Review`; re-exports |
| `signer-hal` | `show_lines` takes plain text lines instead of `DisplayLine` (its only users are the simulator's PIN prompt and the Pi's forwarding, which draw key-less, indent-0 lines, so they draw the same); re-exports. **Not in the brief's owned files: approval asked here** |
| `signer-pi` | `flow.rs`, `key_trial/preprod.rs`, `bin/demo.rs`: text to the model, bits in a `Vec`; `layout.rs` `wrap_lines` on plain lines |
| `signer-sim` | `flow.rs`, `main.rs`, `display.rs`: the same |
| `firmware/stm32-decoder` | the board run above |

`cardano_tx::conway_preview` returns a `serde_json::Value`;
`interpreters/cardano-tx` is not this ticket's. The Pi turns it back into
text with `serde_json::to_string` (keys keep their order, the strings the
same values): one line, `std` only. **Decision for the parent:** keep
that, or ask for a `conway_preview` that returns the text.

## Not verified

- The time per event on the board, and whether it meets 100 ms for the
  largest review (to measure).
- That the walks reach every screen a user can reach; they reach every
  row, page and group of every input, and the random walks cover orders
  of presses the fixed walks do not.
