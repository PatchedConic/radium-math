# Radium Math: Project Plan

Dec 24, 2026 · @Isaiah Ware · Status: not started, next task M0-T1

This is the only planning document. **Part 1** is the big picture. **Part 2** is reference for whoever is building it: rules, tasks, design details and requirements.

# Part 1: The big picture

## 1. What we're building

Radium Math is a desktop app for writing engineering calculations. You write a report with formatted text, images and live math. The math has units, updates as you type, and reads from top to bottom like a page. The finished document exports to PDF.

It is for two people: the **author**, who writes the analysis, and the **checker**, who reviews it.

Four goals settle any argument about the design:

1. **Report-ready.** A calculation reads as a finished report, with no reformatting step.
2. **Dimensionally sound.** Every result is unit-checked. Mixed-up units are an error, never a silent wrong answer.
3. **Safe to open.** Opening someone else's document cannot run code or touch your files or network.
4. **Maintainable.** One hobbyist developer can understand, test and change any part.

## 2. What v1 does

- **Write** headings, text, lists and links directly on the page, with Markdown shortcuts.
- **Calculate** with 2D math typed in place: fractions, powers, Greek letters, your own functions, sums, integrals and root finding.
- **Use units** freely. 2 m + 3.4 in just works, in SI or US customary.
- **Show the work:** formula, then substituted values, then result. Pass/fail checks are listed in a summary.
- **Lay out a report** with captioned images, themes, headers and footers, a title block and numbering.
- **Export** to PDF with the same page breaks as the screen.
- **Keep work safe** with autosave and crash recovery.

It runs on Windows, macOS and Linux as a portable app with no installer, and never uses the network.

## 3. What v1 leaves out

| Later | Not planned |
| --- | --- |
| **v2:** plots, spreadsheet tables, vectors and matrices, equation systems and optimization, parameter sweeps, shared libraries, CSV and Excel import | Multi-user editing |
| **v2 or later:** symbolic math (derivatives and simplify first), HTML and Word export | iOS and Android |
| **v2 to v3:** revision history, comparing revisions, checker sign-off | A general scripting language |
| **v3:** uncertainty propagation | Mathcad file import |

## 4. Key decisions

Changing one of these means updating this table and adding a line to the change log.

| ID | Decision | Why |
| --- | --- | --- |
| D1 | Native window with egui; no webview | One toolchain, and nothing in the app can run JavaScript |
| D2 | Rust | Typst is available as a Rust library. We found no equivalent in Go |
| D3 | Our own WYSIWYG editor | No suitable native library found. This is the main risk (Section 6) |
| D4 | Our own 2D math editor, saved as one line of plain text | Natural on screen, readable in the file |
| D5 | Our own numeric evaluator; no symbolic math | No mature, MIT-compatible algebra library was found |
| D6 | Our own units layer | Units are the core of the product |
| D7 | Evaluate strictly top to bottom | Reads like a report and is easy to reason about |
| D8 | One `.rmath` file: a zip of JSON and images | Safe to read, easy to compare and upgrade |
| D9 | Single user, desktop only | Keeps the document model, IDs and undo simple |
| D10 | Typst does all typesetting, for screen and PDF | One layout engine, so the two agree |
| D11 | Units are typed in their own slot, opened by Space after a number | A unit is never confused with a variable: m is either a meter or a mass |
| D12 | `:=` defines, `=` evaluates | Familiar from Mathcad |
| D13 | Continuous editing with page-break markers, plus a paged preview | Simpler than reflowing text across pages while typing |
| D14 | MIT license; every dependency must be compatible (no GPL) | Keeps the project open |

## 5. How it works

```mermaid
flowchart LR
  IN["You type or click"] --> ED["Edit<br/>update the document"]
  ED --> CA["Calculate<br/>only what changed"]
  CA --> LA["Lay out<br/>with Typst"]
  LA --> SC["Screen"]
  LA --> PDF["PDF"]
```

The code is split into three parts, and the compiler stops them from mixing:

| Part | Job |
| --- | --- |
| `core` | The document, editing, math, units and file format. Testable without a window |
| `layout` | Turns the document into typeset images and PDF pages with Typst |
| `app` | The window: input, menus, panels and files |

The document holds only what you typed. Results are always recomputed, so a stale number is never saved or shown.

## 6. The main risk

We found no existing native Rust editor with in-place formatting and 2D math, so we have to write one. Typst's source code shows the hook we need: every glyph it draws can be traced back to a position in the document. We have read that code but not run it.

So the first real milestone is a throwaway prototype with clear pass/fail criteria (Section 10, M1). If it fails, we fall back to a **block editor**: the page still looks typeset, but clicking a block opens it as text with a live preview. Everything outside the editor stays the same.

## 7. Roadmap

| Milestone | What gets built | Done when |
| --- | --- | --- |
| **M0 Restart** | Clean repo and Rust toolchain | An empty window opens; CI passes on all three OSes |
| **M1 Editor spike** | Throwaway editor prototype | It passes, or we choose the fallback |
| **M2 Calculation** | Math and units, no UI | 10 of your past problems give the right answers |
| **M3 Editor and files** | The real editor, with live math and saving | You can write, save and reopen a document, and recover one after a crash |
| **M4 Engineering completeness** | All units, functions, integrals, show-work, checks | One of your past analyses is rewritten in the app |
| **M5 Report quality** | Images, themes, page layout, PDF | That analysis exports to a PDF fit to hand to a checker |
| **M6 Release** | Hardening, speed, portable builds | The release checklist passes on every OS |

M3 is the first version you can use. M2 is the same whichever way M1 turns out.

## 8. Open questions

| ID | Question | Suggestion | Needed by |
| --- | --- | --- | --- |
| Q6 | Show-work: which values are substituted, and do units show at each step? | Decide from your own reports | M4-T5 |
| Q9 | Region time limit, autosave interval, and the computer used for speed targets | 5 s and 30 s; computer to be chosen | M2-T7, M3-T9, M6-T2 |
| Q10 | Which macOS versions? | Apple Silicon, current plus previous two | M6-T5 |

# Part 2: Development reference

IDs such as UNT-10 are requirements (Section 12), `M2-T4` is a task (Section 10), and D4 is a decision (Section 4).

## 9. Working rules

1. Read `CLAUDE.md`, then the task and the sections it depends on.
2. Work on one milestone at a time, and only on tasks listed under it.
3. Before starting a task, propose how you will do it and wait for approval.
4. When a task is done (code, tests, docs, CI passing), tick its box in the same commit.
5. Ideas outside the current milestone go in the Backlog (Section 13), not into the code.
6. A milestone is finished when its "done when" is met and a fresh-session review finds no open gaps.

## 10. Tasks

### M0 Restart

- [ ] M0-T1 Clear the old code from `main` (kept at tag `archive/typescript`). Remove `docs/adr/`, whose surviving decisions are in Section 4 (MNT-06). Rewrite `CLAUDE.md` and `README.md` for Rust.
- [ ] M0-T2 Cargo workspace with the three crates, shared lints, `unsafe` forbidden, and an empty egui window (MNT-01, MNT-02, MNT-03).
- [ ] M0-T3 CI on Linux, Windows and macOS: format, clippy, tests, coverage gate, `cargo deny`, `cargo audit` (MNT-04, MNT-05, SEC-03, SEC-15).

### M1 Editor spike

Throwaway code on a branch. It answers one question: is WYSIWYG editing on Typst layout good enough to build on?

- [ ] M1-T1 Lay out one paragraph built as Rust content, draw it in egui, and place the caret from glyph spans, including line wraps, bold runs, trailing spaces and an empty paragraph.
- [ ] M1-T2 Typing, click to place, drag to select, arrow keys, and input of accented and Asian text (IME).
- [ ] M1-T3 One math block: enter `sigma := F/(A*2 in^2)` with a fraction, a power, a subscript and the unit slot, with the caret moving through every part.
- [ ] M1-T4 Measure a 50-page document of text and math: keystroke-to-screen time, full pagination time, scrolling, memory.
- [ ] M1-T5 Run it on Windows and Linux (Wayland), and macOS if a machine is available. Record the results and the go or fall-back decision in Sections 4 and 6 (MNT-06). Choose the fonts.

**Pass if all hold:**

1. The caret and clicks land correctly in every T1 to T3 case.
2. A keystroke reaches the screen in ≤ 50 ms in the 50-page document, in a release build (PRF-03).
3. Line breaks on the canvas equal those in the paged layout (EXP-02).
4. Entering the T3 expression feels natural to you.
5. No blocking defect on Windows or Linux.

If 1, 2 or 4 fails and a short fix does not solve it, use the block editor fallback in Section 6 and revise M3.

### M2 Calculation (no UI)

- [ ] M2-T1 Exact fractions and dimensions, with property tests (UNT-08).
- [ ] M2-T2 Unit registry: SI with prefixes, main US customary units, exact factors (UNT-05).
- [ ] M2-T3 Math tree, text syntax and parser, with round-trip tests and limits (MTH-01, SEC-05).
- [ ] M2-T4 Evaluator on quantities: arithmetic, comparisons, standard functions, constants, angles (UNT-01, UNT-02, UNT-07, UNT-10, MTH-13, SEC-02).
- [ ] M2-T5 Offset temperatures (UNT-06).
- [ ] M2-T6 Scope and top-to-bottom walk; errors and blocked regions (MTH-02, MTH-04, MTH-05, MTH-12, REL-02).
- [ ] M2-T7 Change detection, time limit and cancellation (MTH-06, MTH-07, SEC-04). Needs Q9.
- [ ] M2-T8 Display units, unit system defaults and number formats (UNT-03, UNT-04, MTH-11, ACC-01).
- [ ] M2-T9 Golden test runner and the first 10 hand-checked problems from your past work (ACC-02, MNT-07).

### M3 Editor and files

- [ ] M3-T1 Document model, `edit::apply`, selection and undo (EDT-02, EDT-03, FIL-04, PLT-02).
- [ ] M3-T2 Text editing: headings, marks, lists, links (TXT-01, TXT-02).
- [ ] M3-T3 Block layout, position map and canvas, from the spike's findings (PRF-03).
- [ ] M3-T4 Math editing: tree navigation, templates, unit slot with autocomplete (MTH-01, UNT-01).
- [ ] M3-T5 Calculation thread; results and errors drawn beside regions (MTH-03, MTH-06, MTH-12, PRF-04).
- [ ] M3-T6 Typed Markdown shortcuts; copy and paste of text, Markdown and blocks (TXT-05, EDT-04, SEC-12).
- [ ] M3-T7 File format: write, read, limits, migrations (FIL-01 to FIL-05, SEC-10, SEC-11).
- [ ] M3-T8 New, open, save, save-as, close; atomic saves (EDT-01, REL-01, SEC-09).
- [ ] M3-T9 Autosave and recovery (EDT-05). Needs Q9.
- [ ] M3-T10 Menus, toolbar and keyboard access (EDT-06).

### M4 Engineering completeness

- [ ] M4-T1 Full unit library and user-defined units (UNT-05, UNT-09).
- [ ] M4-T2 Display unit and number format per region in the UI (UNT-03, MTH-11).
- [ ] M4-T3 User-defined functions (MTH-08).
- [ ] M4-T4 Sums, definite integrals and root finding (MTH-16).
- [ ] M4-T5 Settle Q6, then show-work (MTH-10).
- [ ] M4-T6 Check regions and summary panel; marking of redefined names (MTH-14, MTH-05).
- [ ] M4-T7 Inline math and live values in text (TXT-03, TXT-04).

### M5 Report quality

- [ ] M5-T1 Images: insert, paste, caption, resize, align (IMG-01 to IMG-04, SEC-06, EDT-04).
- [ ] M5-T2 Themes and page setup (STY-01, STY-02).
- [ ] M5-T3 Headers, footers and title block (STY-03, STY-06).
- [ ] M5-T4 Numbering and cross-references (STY-04, IMG-02).
- [ ] M5-T5 Page-break markers and paged preview (STY-07).
- [ ] M5-T6 Collapse and exclude from export (STY-05).
- [ ] M5-T7 PDF export (EXP-01, EXP-02).

### M6 Release

- [ ] M6-T1 Fuzzing and malicious-file corpus (SEC-14).
- [ ] M6-T2 Fix the reference machine (Q9), then benchmark and tune (PRF-01 to PRF-03).
- [ ] M6-T3 Security review against SEC-01 to SEC-15.
- [ ] M6-T4 Verification suite to 20 problems (ACC-02).
- [ ] M6-T5 Settle Q10; portable builds in CI (PLT-01, PLT-03).
- [ ] M6-T6 Release checklist on every OS, then tag v1.0.0.

## 11. Design details

### 11.1 Crates

| Crate | Owns | Must not use |
| --- | --- | --- |
| `radium-core` | Document model, editing, undo, math parser, units, evaluator, number formatting, file format | egui, Typst, files, network |
| `radium-layout` | Document to Typst content, block images, position map, paged layout, PDF, bundled fonts | egui, files, network |
| `radium-app` | Window, canvas, input, panels, dialogs, clipboard, file reads and writes, threads | Typst directly |

Dependencies go `app → layout → core`. A crate cannot import what is not in its `Cargo.toml`, so the compiler enforces the layers (MNT-02). `cargo deny` bans GUI, network and Typst crates from core's dependency tree (SEC-03).

```text
radium-math/
  Cargo.toml              workspace, shared versions and lints
  deny.toml               license, source and ban rules
  crates/
    core/src/
      doc.rs              Document, Block, Text, settings
      edit/               Caret, Selection, Action, apply, undo
      math/               editing tree, text syntax, parser, Expr
      units/              rational, dimension, registry, conversion
      calc/               scope, evaluator, change detection, results
      numfmt.rs
      format/             JSON schema, migrations, zip
    layout/src/
      content.rs          Block to Typst content
      block.rs            block layout and position map
      paged.rs            pages, page breaks, PDF
      world.rs            Typst's environment: bundled fonts, no files
    app/src/
      main.rs, canvas.rs, panels/, files.rs, calc_thread.rs
  tests/
    golden/               reference documents and expected results
    malicious/            hostile files
  fuzz/                   cargo-fuzz targets
  docs/plan.md
```

### 11.2 Document model

The document is plain data, and the only source of truth. Results are never stored in it (FIL-03).

```rust
struct Document { meta: Meta, settings: Settings, theme: Theme, page: PageSetup, blocks: Vec<Arc<Block>> }

struct Block { id: BlockId, kind: BlockKind }
struct BlockId(u64);        // counter kept in the document, never reused

enum BlockKind {
    Heading { level: u8, text: Text },
    Paragraph(Text),
    ListItem { ordered: bool, depth: u8, text: Text },
    Math(MathRegion),
    Image { asset: AssetId, caption: Text, width: Length, align: Align },
    PageBreak,
}

struct Text { spans: Vec<Inline> }       // formatted runs, inline math, value references

enum MathRegion {
    Definition { name: Name, params: Vec<Name>, expr: MathRow, display: Display },
    Evaluation { expr: MathRow, display: Display },
    Check { expr: MathRow },
}
```

- **Lists are flat.** Each item is a block with a depth, so every block is a leaf and a caret position never needs a path through nested blocks.
- **IDs are counters**, since there is only one user. Pasted blocks get new IDs.
- **Undo is snapshots.** Blocks are shared through `Arc`, so a snapshot copies only a list of pointers. One mechanism covers every block type (EDT-03).

### 11.3 Math: one tree, one syntax

**Editing tree.** What the caret moves through mirrors what is on screen:

```rust
struct MathRow(Vec<MathNode>);
enum MathNode {
    Char(char),
    Frac { num: MathRow, den: MathRow },
    Root { index: Option<MathRow>, body: MathRow },
    Script { sup: Option<MathRow>, sub: Option<MathRow> },
    Paren(MathRow),
    Unit(MathRow),                                         // the unit slot
    Big { op: BigOp, var: Name, from: MathRow, to: MathRow, body: MathRow },
}
```

An unfinished expression, such as an empty denominator, is a valid tree. It shows as an incomplete error until it is filled in.

**Text syntax.** In files, on the clipboard and in tests a row is one line of text: `sigma_max := F/A + 3.4{in}*k`. Writing and rereading a row gives the same row, checked by property tests.

**Parser.** A single parser turns a `MathRow` into an `Expr`, the tree the evaluator uses. Multi-letter names are allowed, so multiplication is always explicit: `F*A`, never `F A`.

**Entry (D11).** Space after a number or `)` opens the unit slot. `/` starts a fraction, `^` a power, `_` a subscript. Greek letters are typed by name. Units are upright and variables italic, and the two never share names.

### 11.4 Editor

Typst draws the page, and core decides what every key does.

This approach is unproven until M1 passes (Section 6).

**Core side.** `edit::apply(&State, Action) -> State` is a pure function. `State` is the document plus a selection, and an `Action` is something like insert text, delete, move or toggle bold. All editing behaviour is tested here, with no window (PLT-02).

**Layout side.** For each block, `layout_block(block, result, theme, width)` returns:

```rust
struct BlockLayout { image: Image, height: f32, positions: PositionMap }

impl PositionMap {
    fn caret_rect(&self, at: &Caret) -> Rect;      // where to draw the caret
    fn hit(&self, point: Point) -> Caret;          // where a click lands
    fn selection(&self, sel: &Selection) -> Vec<Rect>;
}
```

- **How positions work.** We build Typst content directly in Rust and give each text run and math node its own numbered span. Typst returns that number on every glyph, which gives the map.
- **Gaps to fill.** Places with no glyph need explicit handling: empty paragraphs, spaces at line ends, and empty math slots, which are drawn as small boxes.
- **Vertical movement** (Up, Down, Home, End) depends on line breaks, so `app` asks the position map for the target and sends core a "set caret" action.

**Canvas.** The app draws block images in a scrolling column, then the caret and selection on top. Only blocks near the visible area are laid out as images. Layouts are cached by block content, result, theme, width and zoom.

**Keystroke budget (PRF-03).** A keystroke lays out only the block being edited, on the UI thread. Calculation, page breaks and other blocks follow from background threads.

**Page breaks (STY-07).** A background thread lays out the whole document into pages. It uses the same block content and width as the canvas, so line breaks agree, and it returns the positions for the page-break markers. Core assigns heading, figure and equation numbers and passes them to Typst as text, so a block looks the same alone or in a page.

**Markdown (TXT-05).** Typed shortcuts are rules in `edit`. Pasted Markdown is converted to blocks, and anything the model has no type for is dropped (SEC-12).

**Links (SEC-09).** A clicked link shows its address before it opens in the default browser, and only http, https and mailto links open.

### 11.5 Units and calculation

**Quantities.** The evaluator computes directly on quantities, so the value and its dimension are worked out together:

```rust
struct Quantity { si: f64, dim: Dimension, temp: TempKind }
type Dimension = [Ratio<i32>; 7];                     // L M T I Θ N J
enum TempKind { Ordinary, Absolute }                  // Absolute: entered as °C or °F
```

Mixed compatible units need no special handling: 2 m × 3.4 in is 2 × 0.08636 = 0.17272 m² (UNT-10).

**Dimension rules.**

| Operation | Rule |
| --- | --- |
| a + b, a − b, comparisons, min, max | Dimensions must be equal |
| a × b, a ÷ b | Exponents add or subtract |
| aⁿ | If a has a dimension, n must be a constant rational |
| √a, ⁿ√a | Exponents divide by the root index |
| trig, exp, ln, log, hyperbolics | Argument must be dimensionless |
| abs, floor, ceil, round | Keep the argument's dimension |
| ∫ f dx | Dimension of f times dimension of x; limits must match x |
| sum | Every term has the same dimension |
| root(f, x, a, b) | Dimension of x; a and b must match x |

**Angles (UNT-07).** Radian is dimensionless and degree is a unit with factor π/180.

**Temperatures (UNT-06).** Absolute − absolute is a difference; absolute + difference is absolute; absolute + absolute is an error. In ×, ÷ and powers an absolute temperature is used in kelvin. Δ°C and Δ°F are ordinary units.

**Unit registry.** Each unit has a name, symbols, dimension, an exact rational factor where its definition is exact (UNT-08), an optional offset, and whether SI prefixes apply. Factors become `f64` only when used. Each unit system has a table of preferred display units by dimension (UNT-04).

**Scope and change detection.** One walk, top to bottom, keeps a map from name to its latest definition. Each region's cache key is its own input plus the results it read, so only affected regions recompute (MTH-07). A failed definition enters the scope marked failed, and regions that use it show as blocked (MTH-12).

**Numeric methods (MTH-16).** Adaptive quadrature for integrals and a bracketing method (Brent) for roots. Failing to converge is an error.

**Limits.** Evaluation runs on its own thread (PRF-04). Every loop and call checks a deadline and a "newer edit arrived" flag, so a slow region ends as a timeout error (SEC-04). Expression size and depth are limited in the parser, and call depth in the evaluator. Each region runs inside `catch_unwind`, so a bug in one cannot take down the app (REL-02).

```rust
enum RegionResult {
    Ok { value: Display, work: Vec<WorkStep>, pass: Option<bool> },
    Error { code: ErrorCode, message: String },
    Blocked { by: BlockId },
}
```

### 11.6 Safety

Untrusted bytes enter in three ways: opening a file, pasting, and importing an image.

| Threat | Control | Req |
| --- | --- | --- |
| Document text run as Typst code | Content is built as Rust values with text as literal strings; no document text is ever parsed as Typst source | SEC-01 |
| Typst reads files or packages | Our Typst environment serves bundled fonts and this document's own images, and refuses everything else | SEC-06, SEC-07 |
| Runaway calculation | Limits in Section 11.5 | SEC-04, SEC-05 |
| Malicious file | Zip limits on entry count and size; entry names checked against a fixed layout; everything parsed into typed structs before the open document is replaced | SEC-10, SEC-11 |
| Malicious image | Format and pixel limits before decoding; SVG has no scripts or external loads in Typst's renderer | SEC-06 |
| Panic in layout | `catch_unwind` per block; the block shows an error box and stays editable | REL-02 |

`catch_unwind` needs release builds to keep `panic = "unwind"`. A stack overflow cannot be caught, which is why the depth limits are Must.

### 11.7 File format

A document is a `.rmath` zip, written so that the same document always gives the same bytes (FIL-01, FIL-05).

```text
example.rmath
  manifest.json     { "format": "radium-math", "schemaVersion": 1, "appVersion": "0.1.0" }
  document.json     metadata, settings, theme, page setup, blocks
  assets/<sha256>.png
```

- Math is stored in its text syntax, so diffs are readable.
- The file has its own structs, separate from the in-memory model, so that the model can change without changing the format.
- Each schema change adds one migration function with a golden test. Newer versions are refused with a message (FIL-02).
- Saves write a temporary file in the same folder, flush it, then rename it over the target (REL-01).
- Autosave writes a recovery copy to the app's data folder. One found at launch is offered for restore (EDT-05).

### 11.8 Dependencies

This is the approved list: anything else needs the user's approval. Versions are the latest on crates.io on 2026-12-24 where shown. `cargo deny` checks licenses for the whole tree.

| Purpose | Crate | License | Used in |
| --- | --- | --- | --- |
| Typesetting, images, PDF | typst 0.15.1 family: typst, typst-library, typst-layout, typst-syntax, typst-render, typst-pdf (pinned exactly) | Apache-2.0 | layout |
| Window and controls | eframe, egui 0.38.1 | MIT or Apache-2.0 | app |
| File dialogs | rfd 0.18.0 | MIT | app |
| Image clipboard | arboard | MIT or Apache-2.0 | app |
| Atomic saves | tempfile | MIT or Apache-2.0 | app |
| JSON | serde, serde_json | MIT or Apache-2.0 | core |
| Zip | zip | MIT | core |
| Asset names | sha2 | MIT or Apache-2.0 | core |
| Exact fractions | num-rational, num-bigint | MIT or Apache-2.0 | core |
| Caret steps over whole characters | unicode-segmentation | MIT or Apache-2.0 | core |
| Pasted Markdown | pulldown-cmark | MIT | core |
| Property tests (dev) | proptest | MIT or Apache-2.0 | core, layout |

Tools: rustfmt, clippy, cargo-deny, cargo-audit, cargo-llvm-cov (coverage), cargo-fuzz. Bundled fonts need licenses that allow redistribution; they are chosen in M1.

### 11.9 Testing and packaging

1. **Core** (`cargo test`): editing, parser, units, evaluator, files, golden documents. Most tests live here.
2. **Layout:** position map round trips (caret to rectangle to click gives the same caret), line breaks equal on canvas and page, text extracted from the PDF.
3. **App:** kept thin, checked by the release checklist on each OS.

Test names start with the requirement they verify, for example `unt_10_mixed_lengths_multiply`.

CI runs format, clippy with warnings as errors, tests with ≥ 90% core line coverage, `cargo deny` and `cargo audit`, on Linux, Windows and macOS.

| OS | Artifact |
| --- | --- |
| Windows 10 and 11 | `radium-math.exe`, portable |
| macOS | `Radium Math.app` in a `.dmg` |
| Linux | `Radium-Math-x86_64.AppImage` |

Builds are unsigned for now, so macOS and Windows show a warning on first launch.

## 12. Requirements

Must = blocks the v1 release. Should = v1 target, may slip.

IDs are stable and never reused. Withdrawn: MTH-09 (symbolic math), MTH-15 (vectors and matrices), EXP-03 and SEC-13 (HTML export), SEC-08 (webview content policy).

### Terms

| Term | Definition |
| --- | --- |
| Document | Metadata (title, number, revision, author, checker), theme, page setup, and an ordered list of blocks |
| Block | One unit of content with a stable unique ID. v1 types: heading, paragraph, list item, math region, image, page break |
| Math region | A block holding one math expression (stored as plain text, D4) of a given kind: definition, evaluation, or check |
| Definition | `name := expr` — binds `name` for every block below it |
| Evaluation | `expr =` — displays the computed result |
| Check | A boolean condition (e.g. MS ≥ 0) displayed as pass or fail |
| Scope | Symbols visible at a block: all definitions above it, latest definition wins |
| Theme | Named styles (fonts, sizes, colors, spacing, numbering) applied document-wide |

### Editing (EDT)

| ID | Requirement | Pri |
| --- | --- | --- |
| EDT-01 | Create, open, save, save-as and close documents. | Must |
| EDT-02 | Insert, delete and reorder blocks by mouse drag and by keyboard. | Must |
| EDT-03 | Undo and redo cover all block types, including edits inside math regions. | Must |
| EDT-04 | Copy and paste blocks within and between documents; paste plain text and images from the clipboard. | Must |
| EDT-05 | Autosave to a recovery file at a fixed interval (Q9); offer recovery on next launch after a crash. | Must |
| EDT-06 | Every insert and navigation action is reachable from the keyboard. | Should |

### Text (TXT)

| ID | Requirement | Pri |
| --- | --- | --- |
| TXT-01 | Headings levels 1–4; paragraphs with bold, italic, underline, subscript, superscript, inline code and links. | Must |
| TXT-02 | Bulleted and numbered lists, nestable. | Must |
| TXT-03 | Inline display-only math inside text. | Should |
| TXT-04 | Inline live reference to a computed value inside text (e.g. "margin is {MS}"), updating on recalculation. | Should |
| TXT-05 | Markdown syntax typed in text converts to formatting as you type (WYSIWYG): # to #### headings, \*\*bold\*\*, \*italic\*, \`code\`, - and 1. lists, \[text\](url) links. Pasted Markdown converts the same way. | Must |

### Math entry and evaluation (MTH)

| ID | Requirement | Pri |
| --- | --- | --- |
| MTH-01 | Natural-notation entry in place: fractions, roots, powers, subscripted names, Greek letters, sums, definite integrals. | Must |
| MTH-02 | A definition binds a name for all blocks below it. | Must |
| MTH-03 | An evaluation displays its result beside the expression. | Must |
| MTH-04 | Evaluation is strictly top to bottom; using a name defined only below is an error at the use site. | Must |
| MTH-05 | Redefinition is allowed and shadows from that point down; the app marks redefined names visually. | Should |
| MTH-06 | Results recompute automatically after any edit, with no manual step. | Must |
| MTH-07 | Recalculation is incremental: only regions downstream of and dependent on the edit recompute. | Should |
| MTH-08 | User-defined functions with one or more arguments, e.g. f(x, y) := expr. | Must |
| MTH-10 | Show-work display, toggled per region: formula, then substituted values with units, then result. | Must |
| MTH-11 | Number format per document, overridable per region: significant figures or decimals, fixed, scientific or engineering notation. | Must |
| MTH-12 | Errors appear at the failing region in plain language; dependent regions below show as blocked, never with stale values. | Must |
| MTH-13 | Built-in constants (π, e, g₀) and standard functions (trig, inverse trig, hyperbolic, exp, ln, log, abs, min, max). | Must |
| MTH-14 | Check regions show pass or fail; a document summary lists every check and its state. | Should |
| MTH-16 | Definite integrals, finite sums and single-variable root finding over a given interval are computed numerically, with units. A result that does not converge is an error, never a silent wrong answer. | Must |

### Units (UNT)

| ID | Requirement | Pri |
| --- | --- | --- |
| UNT-01 | Any numeric quantity may carry units, entered inline (e.g. 12 kN, 3.5 in). | Must |
| UNT-02 | Dimensions are checked on addition, subtraction, comparison and function arguments; trig, exp and log require dimensionless arguments. A mismatch is an error. | Must |
| UNT-03 | The author may set the display unit of any result (e.g. show σ in MPa); incompatible display units are an error. | Must |
| UNT-04 | A document default unit system (SI or US customary) applies to results with no display unit set. | Must |
| UNT-05 | Unit library: SI base and derived units with all SI prefixes; US customary (in, ft, lbf, lbm, slug, psi, ksi, BTU, °F, °R); common others (bar, atm, kgf, rpm). | Must |
| UNT-06 | Offset temperatures (°C, °F) distinguish absolute temperature from temperature difference. | Must |
| UNT-07 | Angles: radian is dimensionless; degree is a unit converting to radians. | Must |
| UNT-08 | Unit conversion factors are stored as exact rationals where the definition is exact. | Should |
| UNT-09 | Users can define new units in a document. | Should |
| UNT-10 | Arithmetic on quantities in different but compatible units converts automatically, with no manual step: e.g. 2 m × 3.4 in = 0.17272 m², and 2 m + 3.4 in = 2.08636 m. The result shows in its display unit (UNT-03) or the document default (UNT-04). | Must |

### Images (IMG)

| ID | Requirement | Pri |
| --- | --- | --- |
| IMG-01 | Insert PNG, JPEG, WebP and SVG from file dialog, drag-and-drop or clipboard. | Must |
| IMG-02 | Each image has an optional caption, auto-numbered "Figure n". | Must |
| IMG-03 | Resize with locked aspect ratio; align left, center or right. | Must |
| IMG-04 | Images are embedded in the document file; no external links. | Must |

### Layout and styling (STY)

| ID | Requirement | Pri |
| --- | --- | --- |
| STY-01 | Page setup: Letter and A4, portrait and landscape, margins. | Must |
| STY-02 | A theme sets fonts, sizes, colors and heading styles; changing it restyles the whole document. | Must |
| STY-03 | Headers and footers with fields: title, document number, revision, date, page n of N. | Must |
| STY-04 | Auto-numbered equations and sections, with cross-references that update. | Should |
| STY-05 | Regions can be collapsed in the editor and excluded from export. | Should |
| STY-06 | Title block from document metadata: title, number, revision, author, checker, date. | Should |
| STY-07 | Editing is continuous, with page-break markers showing where pages end; a paged preview matches export. | Should |

### Export (EXP)

| ID | Requirement | Pri |
| --- | --- | --- |
| EXP-01 | Export to PDF with vector text and math; text is selectable and searchable. | Must |
| EXP-02 | Exported PDF matches the on-screen layout: same page breaks and numbering. | Should |

### File format (FIL)

| ID | Requirement | Pri |
| --- | --- | --- |
| FIL-01 | A document is one file containing JSON content and embedded assets (D8). | Must |
| FIL-02 | The schema carries a version. The app opens every older version through migrations, and refuses newer versions with a clear message. | Must |
| FIL-03 | Only user input (text, math text, styles, assets) is authoritative; cached results are recomputed on open. | Must |
| FIL-04 | Every block persists its stable unique ID. | Must |
| FIL-05 | Serialization is deterministic (stable key order and formatting) so diffs are minimal. | Should |

### Security (SEC)

Documents are data, never code: no path may exist from document content to code execution, file access or network access.

| ID | Requirement | Pri |
| --- | --- | --- |
| SEC-01 | No document content is ever executed or interpreted as code. Document text and math never reach Typst as markup or script, only as literal content. | Must |
| SEC-02 | Math is evaluated only by our own evaluator, from a parsed tree. Functions not in the built-in table or defined in the document are errors. | Must |
| SEC-03 | Calculation code has no file, network or UI access: it lives in a crate with no such dependency. | Must |
| SEC-04 | Each region has a time limit (Q9), checked inside every loop and call of the evaluator; on breach the region shows a timeout error and the rest of the document continues. | Must |
| SEC-05 | Parse-time limits on expression size and nesting depth, and a run-time limit on call depth. | Must |
| SEC-06 | SVG images cannot run scripts or load external resources. | Must |
| SEC-07 | The app makes no network requests at all. | Must |
| SEC-09 | The app reads and writes only files the user chose, plus its own recovery and settings folder. It starts no other processes, except to open a clicked link in the default browser after showing its address. | Must |
| SEC-10 | Files are validated against the schema before use; invalid input is rejected with an error, never partially loaded. | Must |
| SEC-11 | The file container is protected against path traversal and decompression bombs (size and entry-count limits). | Must |
| SEC-12 | Pasted content is reduced to the document model's own block and mark types; everything else is dropped. | Must |
| SEC-14 | Fuzz tests cover the file parser and the math parser and evaluator. | Should |
| SEC-15 | `Cargo.lock` is committed; `cargo audit` and `cargo deny` run in CI. | Should |

### Platforms (PLT)

| ID | Requirement | Pri |
| --- | --- | --- |
| PLT-01 | Runs on Windows 10 and 11 (x64), macOS on Apple Silicon (versions: Q10), and Linux x64 (Fedora and Ubuntu LTS, Wayland and X11). | Must |
| PLT-02 | All document, editing and calculation logic runs and is tested without a window. | Must |
| PLT-03 | Runs without installation or administrator rights: Windows portable .exe (the same one on 10 and 11), macOS .app, Linux AppImage. Opening it needs no network access. | Must |

### Performance (PRF)

These numbers are provisional until the reference machine is fixed (Q9).

| ID | Requirement | Pri |
| --- | --- | --- |
| PRF-01 | Cold start to an editable document in ≤ 2 s. | Should |
| PRF-02 | Full recalculation of a 200-region document in ≤ 500 ms. | Should |
| PRF-03 | Keystroke-to-screen latency ≤ 50 ms in a 50-page document. | Must |
| PRF-04 | Computation never blocks the UI thread. | Must |

### Reliability (REL)

| ID | Requirement | Pri |
| --- | --- | --- |
| REL-01 | Saves are atomic (write temp file, then rename); a crash mid-save never corrupts the existing file. | Must |
| REL-02 | A failure in any one region or block, including a panic, never closes the app or blocks editing. | Must |

### Accuracy (ACC)

| ID | Requirement | Pri |
| --- | --- | --- |
| ACC-01 | Numbers are stored at full double precision; display rounding never changes stored values. | Must |
| ACC-02 | A verification suite of hand-checked engineering problems passes, each to relative error ≤ 1e-12 or exactly. | Must |

### Maintainability (MNT)

| ID | Requirement | Pri |
| --- | --- | --- |
| MNT-01 | No `unsafe` in this repo's code. Every lint exception carries a reason. | Must |
| MNT-02 | Layers depend inward only: app → layout → core. Each layer is its own crate, so the compiler enforces it. | Must |
| MNT-03 | Typst is used only in the layout crate and egui only in the app crate, so an upgrade of either touches one crate. | Must |
| MNT-04 | Core code has ≥ 90% line coverage; the units layer has property-based tests. | Should |
| MNT-05 | Linting and formatting are enforced in CI. | Must |
| MNT-06 | Architecture decisions are recorded with their reasons in Section 4, and changes to them in the change log. | Must |
| MNT-07 | Golden-file tests: reference documents whose computed output must match stored expected results. | Must |

### Verification

Every requirement is verified by Test (T), Demonstration (D), Inspection (I) or Analysis (A); every automated test is tagged with the requirement ID it verifies, which gives traceability.

| Area | Primary method | How |
| --- | --- | --- |
| MTH, UNT, ACC | T | Unit tests on core; golden-file reference documents; property-based unit tests (e.g. convert A→B→A returns A) |
| SEC | T, I | Fuzzing; a corpus of malicious documents (oversized, deeply nested, hostile SVG, zip bombs, text containing Typst code); dependency check of the core crate (SEC-03) |
| EDT, TXT, IMG, STY | T, D | Editing tests on core with no window; layout and hit-test tests; release demo checklist |
| EXP | D, I | PDF of each reference document reviewed against the screen |
| PLT | D | Release checklist run on Windows, macOS, Fedora (Wayland) and Ubuntu (X11) |
| PRF | T | Benchmarks in CI on a large reference document |
| MNT | I, T | Lint and license checks in CI; crate boundaries; coverage report |

The verification suite (ACC-02) should begin with 20 problems from your own past analyses with known answers, covering both SI and US customary units.

## 13. Backlog

- Command-line tool to check a document or export its PDF.
- Screen-reader support for the document area.

## 14. Change log

- 2026-12-24: Restarted in native Rust. Dropped multi-user editing, mobile, symbolic math, vectors and matrices, and HTML export from v1. Merged the requirements, architecture and plan into this file. The TypeScript version and its documents are at tag `archive/typescript`; task IDs in commits before that tag refer to the old plan.
