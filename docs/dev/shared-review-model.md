# One review model for the Pi and the STM32 controller

Status: built and measured, design approved after two reviews ([issue 71](https://github.com/paolino/air-gap-signer/issues/71)).
The STM32 controller must behave as the Pi signer does: the same review,
controls, confirmation and messages
([front board](https://github.com/paolino/air-gap-signer/blob/main/hardware/front-board/README.md)).
This is the first of five steps: 71 the review model, 72 the kit's
display, 73 controls and PIN, 74 confirm and sign, 75 the USB link.

## Who this is for

Whoever writes the kit's display driver (issue 72) or moves the session
onto the board (issues 73 and 74), and whoever reviews whether the Pi's
screens stayed the same.

## Results

| | Before (`signer-core` `display.rs`, `review.rs`) | `crates/review-model` |
|---|---|---|
| Heap | the parsed JSON, the flattened lines, the tree, every screen | none: the crate does not link `alloc`; 0 allocations counted on the host and on the board |
| Memory on the board, largest review (98,304 bytes of text) | could not run there | text 98,304 B + entry bits 18,432 B + the review 2,452 B (measured by the firmware; 2,560 B at most, checked at compile time) + stack at most 6,760 B (measured, walks included) |
| Same screens as the Pi | | 247 decoder reviews × 5 grids, the Pi's 21 × 11 among them, 3,651,299 presses, every screen, outcome and count equal to the old review; 825,598 presses on a synthetic corpus of other JSON shapes; 152 random walks stopped at a nested undo, where the old review was wrong (issue 77) |
| Same refusals as `serde_json` | | 344,241 truncated and mutated texts, and hand-made cases for every rule |
| Board equals host | | 243 reviews at 22 × 11 (not the Pi's grid, which is 21 × 11; see [The grids](#how-screens-unchanged-is-proved)): every screen of 640,709 presses by digest, the pages of 221 full walks as text, over RTT |
| Slowest press on the board, 64 MHz | | under 100 ms on 233 of 243 walks, under 8.7 ms on every mainnet transaction; up to 170.9 ms (10,937,651 cycles) on the 10 reviews built to be the largest (1,800 to 5,200 rows in one level, or a 33 KB value): the 100 ms target is missed there ([Time per press](#time-per-press)); at 250 MHz (issue 72), at the Pi's 21 × 11, at most 43.8 ms (10,943,208 cycles) on every walk ([On the board](#on-the-board)) |
| Code | 1,381 lines with their tests, `std` | 2,041 lines, `no_std`, and 465 more for the walks the tests and the board drive (feature `walk`); the firmware with the model and its walks is 120,508 bytes of code (68,280 with the decoder alone) |

## Before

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
lines, tests included) held the whole review: the tree, the cursor, the window, the
pages of a value, the collapsible groups, accepting a branch unread and
undoing it, and the guided reading the Sign mode starts. Every step
allocated. Callers, all moved to the new crate: `signer-pi` (`flow.rs`, `key_trial/preprod.rs`,
`bin/demo.rs`), `signer-sim` (`flow.rs`), `signer-core`'s `session.rs`.

## Decisions

| Question | Chosen | Rejected | Why |
|---|---|---|---|
| Where the shared model ends | the review: its tree, cursor, window, pages, groups, accepting and undoing, guided reading, and the review's button handling | also the session (Review, Sign, Keys modes), the key menu, the button arming | the session holds keys and signatures through the `Signer` trait and the key menu holds slots: both are issue 74's, and they need the review only through `remaining`, the guided reading and the screen it draws, which this model exposes. The arming lives in `signer-pi/src/buttons.rs`, a property of the input hardware: issue 73 with `panel-input` |
| Where it lives | a new crate, `crates/review-model`: `no_std`, no dependencies, no `alloc` | making `signer-core` `no_std` behind a feature | `signer-core` also holds the WASM sandbox, backups, crypto and the signing spec, all `std`; a crate that does not link `alloc` cannot allocate, which makes "no heap" a property of the build, not only of a test |
| What it consumes | the review as JSON text, in a buffer the caller owns (`&str`) | events streamed from the decoder; re-running the decoder's review pass for each screen | the decoder already writes text through a sink and its largest review is bounded (`REVIEW_MAX`, 98,304 bytes); the Pi's WASM path already has text, and today parses it only to flatten it. Re-running the review pass costs up to 478 ms on the board for one press ([decoder](streaming-decoder.md#memory-and-time)). Events would need a second interface on the decoder, which this ticket does not own |
| What it keeps of the review | nothing but the text: positions into it, and three bits per entry | a tree of nodes; an index of entries | a tree or an index grows by a word or more per entry; the bits are the only state that the text cannot give back |
| What it yields | a screen, written through a sink: the header row, then each row's text in pieces with its marks (selected, pending, waived), or a value's page | a `View` of `String`s; a fixed array of rows | the decoder's own pattern ([Sinks](streaming-decoder.md#sinks)): the kit's driver draws rows as they come and needs no screen buffer; the Pi builds today's `View` from the same calls, so its drawing code does not change |
| Text the model refuses | RFC 8259 JSON, nested at most 127 deep, with no lone surrogate and no leading byte-order mark ([Refusals](#refusals)): what `serde_json` refuses today, except a number outside the range of a 64-bit float | `serde_json`'s own range rule for numbers | `serde_json` refuses `1e400` and even `1.7976931348623158e308`, which Rust's own float parser takes as finite (measured by the reviewer); copying that cutoff needs a float parser on the board to refuse a number the model then shows as written anyway. The reason's wording changes (the model names the byte position and the rule) |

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
        -> Result<Self, ReviewError>;
        // GridTooSmall, Empty, Malformed { at, reason },
        // TextTooLong (over u32::MAX bytes), BitsTooShort { need }
    pub fn handle(&mut self, event: ButtonEvent) -> Outcome;
    pub fn view(&self, screen: &mut impl Screen);
    pub fn screen_rows(&self) -> usize;               // the session sizes its own lists by it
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
not covered; drawn as waived = covered; pending = still cut, or a child
unseen or pending (as today).

**The rules for #5 and the three bits:**

- *seen* and *opened* never change while the entry is covered: what is
  shown inside an accepted branch is not counted as read.
- *accepted* changes only by #5 on that entry. #5 on an accepted entry
  clears its *accepted*, whether or not an ancestor is also accepted; #5
  on a pending entry sets it (a covered entry is never pending). Otherwise #5 approves
  when nothing is left, and does nothing when something is.
- So undoing an acceptance gives back exactly the state from before it,
  which is what today's saved copy of the branch means to do, with no
  copy; an entry undone while an ancestor is still accepted stays
  covered (drawn waived, not pending) until that ancestor is undone too.
- The header's `N waived` counts the entries whose *accepted* is set, as
  today counts its saved branches.

The rest of the state is the path from the root to the level shown
(each level gone into: the group, the heading it is listed under, whether
an ancestor is accepted, and the cursor and first row on screen to go
back to; 36 bytes, at most 64 levels since each goes two deeper), the
cursor and first row of the level shown, the detail page, the count of
accepted branches and the count of entries still to show (kept up to
date, so the header's "N left" does not need a scan). The header of the
level shown, and of its selected entry, comes from that path; the
guided reading's entry can be anywhere, so its header reads the text in
order up to it.

**What a row shows is computed from the text when it is drawn.** Keys
and values are unescaped and spelled out as today (`\u{hex}` for every
character outside printable ASCII, `\\` for a backslash, quotes around a
string that is empty or starts or ends with a character for which
`char::is_whitespace` holds, as `str::trim` decides today (so `\u{a0}`
and `\u{3000}` count), `[0 items]` and `{}` for an empty list and an
empty object (a non-empty one is a group and shows only its key), list
items `_i` below the top level and `[i]` at it).
Every character the model writes is then ASCII except `…` and `›`, so
widths are counted without decoding. Cutting a value in its middle
needs its length first: two scans of one string.

## Memory

With `L` the text's length in bytes and `D` = 127 the deepest nesting:

- **entries**: a value holding n entries (itself included) is at least
  2n − 1 bytes long. A scalar is n = 1 and at least 1 byte; a list or
  object of k ≥ 1 children holding n₁ … n_k is at least its two brackets,
  the children and k − 1 commas, 2 + Σ(2nᵢ − 1) + k − 1 = 2(1 + Σnᵢ) − 1
  (an object's keys only add); an empty one is n = 1 and 2 bytes. So a
  text of `L` bytes holds at most N = ⌊(L + 1) / 2⌋ entries, reached by
  `[0,0,…,0]`;
- **entry bits**: `state_bytes(L)` = ⌈3N / 8⌉, a buffer the caller
  passes in; a shorter one is refused (`BitsTooShort`), not a panic;
- **the review itself**: positions, ranks, cursors and counts are `u32`
  on every target (a text over `u32::MAX` bytes is refused,
  `TextTooLong`); the path is (D + 1) / 2 = 64 levels of 36 bytes
  (2,304 B), the rest about 150 B: 2,452 B on the board (the firmware
  prints `size_of::<Review>()`), at most 2,560 B on a 32-bit target,
  checked at compile time (a bound of 2,000 fails the build, recorded);
  the design said 2,160 B, before each level kept its heading for the
  header;
- **stack**: no recursion in the model (the depth limit makes every
  walk an explicit path); the deepest walk of an entry's branch keeps a
  frame per depth, 1,032 B, and a guided page's header the entries down
  to it, 1,536 B; measured on the board with the walks that drive it:
  at most 6,760 B;
- **heap**: none; the crate does not link `alloc`.

**On the board**, where the text is the decoder's review, `L` ≤
`REVIEW_MAX` = 98,304: the text buffer 98,304 B, the entry bits 18,432 B,
the review 2,452 B and the stack at most 6,760 B: 125,948 B of the
640 KiB of RAM, besides the decoder's workspace (27,652 B). On the Pi
the same formula holds for any `L`; the Pi allocates the bits with a
`Vec` of `state_bytes(L)` bytes, outside the model.

## Time per press

Each press costs at most a fixed number of scans over the text, so at
most `k · L` byte steps for a fixed `k`:

- moving down within a level reads on from the cursor's known position;
  moving up, going back and entering a group read the level from its
  start (JSON cannot be read backwards);
- the "pending" mark of each row on screen reads that row's branch; rows
  on screen are siblings or their children, so together at most twice
  the level;
- accepting or undoing reads the branch, to keep the count left;
- whether a row is too long stops counting as soon as it knows (it still
  finds the end of each string it reads, so the cost stays linear in
  the string); a value's page is written from one reading of the value; a string of printable
  ASCII with no escape (hex, addresses) is cut and paged by slicing its
  bytes;
- a press of the guided reading reads the text up to the next entry
  left to read, and up to it once more for its header.

**Measured on the board** at 64 MHz, the press handled and its screen
drawn into the digest (the hashing counted in), the slowest press of
each walk (board runs 5 and 6): 233 of the 243 walks stay under 100 ms,
and every walk of the second image (the 201 committed mainnet
transactions, and the footprint inputs and fixtures not in the first)
under 8.7 ms (554,552 cycles). **The target is missed on 10 walks**, all
over reviews built to be the largest the decoder writes. Which press it
was, found on the host from the step the board names (the walks are
deterministic): on 9, reviews of 43 to 73 KB with 1,800 to 5,200 rows in
one level (asset names), an Up that wraps from the first row of that
level to its last, or a Back into it, slowest 10,937,651 cycles,
170.9 ms; both read the level from its start, then once more to place
the window. On the tenth, a #5 accepting a 33 KB inline datum unread,
6,980,095 cycles, 109 ms: accepting reads the branch to keep the count
left.
On the host every kind of press at that level costs about the same
(600 to 800 µs), since the pending mark of the heading above those rows
reads all of them too. So no single change brings these under 100 ms
at 64 MHz; the options, for the parent: the controller at its rated
250 MHz (it runs at 64 MHz from its internal oscillator in this
firmware; about four times faster, not measured), or keeping, per level
shown, a table of row positions and a pending count per row, which the
design named and which makes the model's state grow with the level.

Two costs found on the board were removed before these figures: every
header read the text from the start to find its branch (now kept with
the levels), and each row of a long value's page read the value from its
start (now one reading per page); together they had made the slowest
press 92 ms on 33 KB and a walk of the 68 board inputs take more than 40
minutes.

## What changes on screen, and what does not

Nothing changes for any review the decoder writes, on any button
sequence, except where two accepted branches nest, which today has two
defects. On every other sequence the rules above give today's screens.

**The case.** `{"o": {"h": {"a": {"x": <61 chars>, "y": <61 chars>}}}}`
at 22 × 11: `x` and `y` are cut values in `a`, inside `h`. Today's
screens below were measured at the base commit `2ca9ca8` (by a probe of
this design and, independently, by the design's reviewer); the new
model's follow from the rules and become its regression tests. A row is
written `text [marks]`: `p` pending, `w` drawn waived.

Common start, the same on both:

| Step | Header | Rows inside `h` |
|---|---|---|
| Open `h` | `o›h 2 left` | `a [p]`, `x [p]`, `y [p]` |
| #5 on `x` (accept) | `o›h 1 left` | `a [p]`, `x [w]`, `y [p]` |
| Back, #5 on `h` (accept) | `REVIEW 2 waived` | |
| Open `h` | `o›h 2 waived` | `a [w]`, `x [w]`, `y [w]` |

1. **Inner first: undo `x`, then `h`.** Today `x` comes back pending
   inside an accepted `h`; undoing `h` then restores `x` as it was when
   `h` was accepted, that is as if read, while `x` is no longer counted
   as accepted: `x` counts as read although its value was never shown,
   and Confirm approves once `y` is read (issue 77). The new model keeps
   `x` covered while `h` is accepted and gives it back cut when `h` is
   undone.

   | Step | Today | New |
   |---|---|---|
   | #5 on `x` (undo) | `o›h 1 left`; `a [p w]`, `x [p]`, `y [w]` | `o›h 1 waived`; `a [w]`, `x [w]`, `y [w]` |
   | Back, #5 on `h` (undo) | `REVIEW 1 left`; `h [p]` | `REVIEW 2 left`; `h [p]` |
   | Open `h` | `o›h 1 left`; `a [p]`, `x`, `y [p]` | `o›h 2 left`; `a [p]`, `x [p]`, `y [p]` |
   | read `y` in full (Open, page to its end, Back) | `o›h done` | `o›h 1 left`; `x [p]` |
   | #5 on `y` | `Confirmed` | nothing (`Continue`): `x` is still to read |

2. **Outer first: undo `h`, then `x`.** Today undoing `h` clears the
   waived mark of everything under it, `x` included, while `x` is still
   an accepted branch: `x` is drawn neither waived nor pending while the
   header counts it (`1 waived`). The new model draws `x` waived as long
   as it is accepted. Counts and outcomes are the same.

   | Step | Today | New |
   |---|---|---|
   | Back, #5 on `h` (undo) | `REVIEW 1 left`; `h [p]` | the same |
   | Open `h` | `o›h 1 left`; `a [p]`, `x`, `y [p]` | `o›h 1 left`; `a [p]`, `x [w]`, `y [p]` |
   | read `y` in full | `o›h 1 waived`; `x` | `o›h 1 waived`; `x [w]` |
   | #5 on `x` (undo) | `o›h 1 left`; `x [p]` | the same |

Interpreter output that is not the decoder's (the WASM path accepts any
interpreter) can show four further differences, none reachable from the
Cardano decoder, whose review holds only strings and no repeated key:

3. **Numbers are shown as written.** Today `serde_json` re-formats them
   (measured): `1.50` shows `1.5`, `1e2` shows `100.0`, `-0` shows
   `-0.0`, and `123456789012345678901` shows `1.2345678901234567e+20`,
   which drops digits. Integers within 64 bits look the same both ways.
4. **A repeated key shows every value, in order.** Today the last value
   replaces the first, in the first one's place (`{"a":"1","b":"2","a":"3"}`
   shows `a: 3`, `b: 2`).
5. **A number of any size is accepted.** Today `serde_json` refuses a
   number outside a 64-bit float's range (`1e400`, and from
   `1.7976931348623158e308` up); the model shows it as written.
6. **The wording of a refusal of malformed text.** The set refused is
   the same, apart from 5.

Approved by the parent (2026-12-06); each has its own test.

## Refusals

The model accepts a text exactly when all of these hold, and refuses it
otherwise, naming the byte position and the rule:

- it is one JSON value by RFC 8259 (values, objects, arrays, numbers,
  strings and their escapes; whitespace is space, tab, line feed and
  carriage return), with whitespace allowed before and after it and
  nothing else after it;
- no array or object is nested more than 127 deep (`serde_json`'s
  recursion limit: 127 accepted, 128 refused, measured);
- every `\uD800`–`\uDBFF` escape is followed by a `\uDC00`–`\uDFFF`
  escape, and no `\uDC00`–`\uDFFF` escape stands alone;
- it does not start with a byte-order mark (`serde_json` does not skip
  one).

Characters below U+0020 inside a string are refused by RFC 8259 itself;
the text is a `&str`, so its UTF-8 is already valid. Any further
disagreement with `serde_json` that the refusal test finds is added
here, or fixed, before the code is accepted.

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
inputs have no review and are counted as such. Beside them, a synthetic
corpus of JSON shapes the decoder never writes but other interpreters
may: depth 127; a top-level list (`["a","b"]`, `[[1,2]]`) and top-level
scalars (`"hello"`, `" "`, `true`, `null`); empty keys; `{}` and `[]`
at the top and nested; booleans, `null` and integers at the 64-bit
limits; non-ASCII text and surrogate pairs (`\uD83D\uDE00`); control
characters, backslashes and Unicode blanks (`\u00a0`, `\u3000`) at
either end of keys and values; values whose `key: value` is exactly
`cols − 2`, `cols − 1` and `cols` wide, and whose key leaves exactly
`MIN_VALUE` columns and one fewer; a value so long that at 16 × 4 the
guided reading's page counter fills the header (no room for the
branch).

**The grids.** 21 × 11, the Pi's: 240 × 240 at the 18-pixel font, where
`FbDisplay` fits (240 − 4 − 11) / 11 + 1 = 21 columns (an advance of 11
px, glyphs inking up to 11 px right of their cell, a 4-pixel cursor
stripe) and 11 rows; the kit's display is also 240 × 240 and draws with
the same font ([The review on the STM32 kit's display](kit-display.md)).
22 × 11, which this design first took for the Pi's grid, and at which
the board walks below ran; 21 × 11 was added by issue 72. 30 × 15 (the
kit with an 8 × 16 bitmap font, in case issue 72 chose one); 16 × 4 (the smallest accepted); 80 × 48 (the
simulator).

**The walks**, the same for the oracle and the model, each step
comparing the outcome, `remaining`, and the whole screen (header, every
row's text, its selected, pending and waived marks):

- *every level*, on each row the cursor stops at, in this order:
  1. #5 twice (accept, undo) when the row is pending, before anything
     reads it;
  2. Open. A value: paged down to its last page with Down, back to the
     first with Up, down again with `DownHeld` and up with `UpHeld`,
     then Back. A group whose name is not cut: entered, its level walked
     the same way, then Back. A group whose name is cut (every 56-digit
     policy under `assets` and `mint`): Open shows the name, and Open
     again enters. When the name spans pages, the second Open comes on
     its first page, entering before the name was read to its end; the
     row is then visited again after Back, the name paged to its last
     page, and Open enters;
  3. after the rows: held Up and Down to both ends, and one wrapping
     press each way;
- *the ends of a review*, each on its own fresh review: Reject from the
  first level and from a value's page (`Rejected`); after the whole walk,
  #5 with nothing left (`Confirmed`, header `done`); and on a review
  where every pending branch was accepted, #5 with nothing left
  (`Confirmed`, header `N waived`);
- *the guided reading* (`first_unread`, `unread_view`, `advance_unread`
  until nothing is left), on a fresh review, and on one partly read and
  with a branch accepted: the walk above stopped after its first half
  of the rows, with the first pending row there accepted;
- *random walks*: 1,000 events per input and grid from a fixed seed,
  over every event but Reject (which ends a walk, and is covered
  above). A walk stops, and is counted, at the first #5 that undoes an
  accepted entry that has an accepted ancestor or an accepted
  descendant (differences 1 and 2); the two cases are pinned by their
  own tests instead.

**Refusals.** Every review text, truncated at every byte for texts up
to 2 KB and mutated at 1,000 seeded positions otherwise, plus hand-made
cases for each rule under [Refusals](#refusals) (depth 127 and 128,
lone and reversed surrogates, a leading byte-order mark, control
characters, trailing characters, every malformed number form): the model
refuses exactly when `serde_json` does, except for numbers outside a
64-bit float's range, which the model accepts (difference 5, with
`1e400` and `1.7976931348623158e308` as its cases).

**No heap.** A test binary with a counting allocator builds the review,
runs the walks and draws every screen into a fixed buffer: 0
allocations. Shown able to fail first, with a screen sink that
allocates.

**Measured.** The equivalence test (`just test-review-model`, release
profile, in `just ci`; the whole release suite takes about 40 s on 56
cores) compares 247 reviews of the 279
corpus inputs (36 refused by the decoder, 4 fixtures also as the Conway
preview) at the 5 grids: 3,651,299 presses, every screen, outcome and
count equal, 731,965 of them at the Pi's 21 × 11; 152 random walks
stopped at a nested undo. The synthetic corpus, its shapes built for each
grid's width and walked at every grid, adds 825,598 presses, equal.
Before 21 × 11 was added (issue 72), 4 grids, 2,919,334 and 528,737
presses. The refusal test checks 344,241
texts. The checks were seen failing: against the stub that refused
everything (commit `8dc60c6`), against the ellipsis cut one column off,
against an undo that ignores an ancestor's acceptance (the issue 77
test), and against a last character never read (the synthetic shapes);
the allocation count with a screen that allocates.

## On the board

The firmware (`firmware/stm32-decoder`) writes each review the decoder
accepts a third time, into a text buffer of `REVIEW_MAX` bytes, and runs
the walks of `review_model::walk` on it. Board runs 5 and 6 below walked
22 × 11, taken then for the grid of the Pi and of the kit with the Pi's
font; the Pi's grid is 21 × 11 ([The grids](#how-screens-unchanged-is-proved)),
which the host's equivalence test compares since issue 72 (the host
report also walks 30 × 15). Per input it
prints over RTT:

```text
WALK name=<n> grid=22x11 steps transcript_bytes random_stopped digest slowest_event_cycles slowest_step stack_bytes allocations
PAGES-START name=<n> grid=22x11 / P <line> ... / PAGES-END
```

The digest is blake2b-256 of the transcript of every scenario: each step,
its outcome, the count left and the whole screen, header and marks
included (`walk::Transcript`, the same code on both sides). The pages are
the full walk's transcript, printed when it is under 64 KiB, with `…` and
`›` spelled `\u{2026}` and `\u{203a}` (a first run printed them as they
are, and the debug channel split one between two reads; the digests,
computed on the board, were equal). The host prints the same lines from
`cargo run -p review-model --example walk_report`, and
`firmware/stm32-decoder/scripts/compare-walks.sh` compares them; it was
seen failing on copies of a board report with one digest character and
one page row changed.

Two images, because the corpora do not fit one with their walks' time on
the board: `inputs.txt` (68 inputs, 41 reviewed, 19 minutes on the board) and
`inputs-review-corpora.txt` (the 201 committed mainnet transactions and
the footprint inputs and fixtures not in the first, 211 inputs, 202
reviewed, 6 minutes). `scripts/run-walks-on-board.sh` is the footprint
measurement's runner with a longer limit (`BOARD_TIMEOUT`, default 40
minutes).

Board runs 5 and 6, images built from commit `b704007`:

| | `inputs.txt` | `inputs-review-corpora.txt` |
|---|---:|---:|
| reviews walked | 41 | 202 |
| presses, all compared by digest | 417,881 | 222,828 |
| full walks compared as text | 21 | 200 |
| allocations | 0 | 0 |
| deepest stack, walks included | 6,760 B | 6,760 B |
| slowest press | 10,937,651 cycles, 170.9 ms | 554,552 cycles, 8.7 ms |

**At the Pi's grid, 21 × 11, and 250 MHz** (issue 72: board run 10 for
`inputs.txt`, image built from `5000f6e`; board run 9 for the second
image, from `db642cb`; the review model unchanged since `b704007`):

| | `inputs.txt` | `inputs-review-corpora.txt` |
|---|---:|---:|
| reviews walked | 41 | 202 |
| presses, all compared by digest | 417,929 | 222,743 |
| full walks compared as text | 21 | 200 |
| allocations | 0 | 0 |
| deepest stack, walks included | 6,760 B | 6,760 B |
| slowest press | 10,943,208 cycles, 43.8 ms | 504,614 cycles, 2.0 ms |

The slowest press costs the same cycles as at 64 MHz and a quarter of the
time: every press of the walks is now under the 100 ms target. The kit's
display adds to a press the wait for the refresh and the drawing, at most
47.7 ms with both
([The review on the STM32 kit's display](kit-display.md#results)).

The decoder's own comparison with the Pi (`compare-with-pi.sh`) still
holds on the first image: 68 inputs, 907,239 bytes of review output
identical, 0 allocations.

The walks on the board are bounded (`walk::BOARD`): 1,000 random presses
and at most 200 pages per guided reading, against every page in the
equivalence test; read in full, the guided readings of the largest
reviews alone would hold the shared board for hours.

## Retiring the old path

Removed in the same change: `signer-core/src/display.rs`
(`json_to_lines`, `DisplayLine`, `render_text`) and the old `review.rs`,
its tests rewritten against the new crate (the same assertions, from JSON
text, `crates/review-model/tests/review.rs`), and every `serde_json` parse
made only to feed the review (`serde_json` is now a dev-dependency of
`signer-core`).

| Crate | Change |
|---|---|
| `crates/review-model` | new; workspace member |
| `signer-core` | `review.rs` re-exports the model and keeps `View` and `Row`, built by a `Screen` that collects what the model writes; `session.rs` holds the new `Review` |
| `signer-hal` | `show_lines` takes plain text lines instead of `DisplayLine`; its users, the simulator's PIN prompt and the Pi's forwarding, drew key-less, indent-0 lines, so they draw the same |
| `signer-pi` | `flow.rs`, `key_trial/preprod.rs`, `bin/demo.rs`: text to the model, bits in a `Vec` (`bits_for`); `layout.rs` `wrap_lines` on plain lines; `display.rs` and `bin/signer-pi.rs` forward `show_lines` |
| `signer-sim` | `flow.rs`, `main.rs`, `display.rs`: the same |
| `firmware/stm32-decoder` | the board run above |

The Pi's native Cardano path turns `cardano_tx::conway_preview`'s value
back into text with `serde_json::to_string` (decided: a text-returning
`conway_preview` is not this ticket's).

`docs/dev/streaming-decoder.md` ("How the Pi consumes it") and
`docs/dev/phases.md` now name the shared model.

## Not verified

- The 100 ms target on the 10 walks over it, all on the largest built
  reviews: missed at 64 MHz
  ([Time per press](#time-per-press)); met at 250 MHz since issue 72
  (at most 43.8 ms), not measured at 22 × 11 there.
- On the board the guided readings are bounded to 200 pages and the
  random walks to 1,000 presses; the host's equivalence test reads every
  page. Board runs 5 and 6 walked 22 × 11 only, not the Pi's 21 × 11.
- That the walks reach every screen a user can reach: they reach every
  row, page and group of every input, and the random walks cover orders
  of presses the fixed walks do not.
- No display was driven: the screens are text (issue 72).
- A key long enough to span pages is read once per row of its page,
  where a long value is read once per page: linear for a fixed screen,
  and Cardano keys are short; not measured.
