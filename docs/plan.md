# Radium Notebook: Project Plan

Dec 31, 2026 · Isaiah Ware · Status: M5 in progress · Next task: review M5 in a fresh session, which closes it

**Abstract.** Radium Notebook is a desktop app for writing engineering calculations as finished reports. Text, images and live math share one page, every result is checked for consistent units, and the document exports to PDF. This plan defines version 1 (v1): what it must do, how it is built, and the order of work.

The app is written in Rust as three separate parts: the calculation and document logic, page layout using the Typst typesetting library, and a native window using the egui interface library. Documents are treated as data and never as code, so opening someone else's file is safe.

The main risk is the editor. We found no Rust library that combines formatted text with 2D math entry, so we have to write one. A throwaway prototype (M1) showed that the approach works, with some gaps still to test, and a simpler block editor remains the fallback. Work then moves through calculation (M2), the real editor and file saving (M3), full engineering features (M4), report layout and PDF export (M5), and release (M6). The app is first usable at the end of M3.

**Contents**

- [Roadmap](#roadmap)
- [Part A: Requirements](#part-a-requirements)
  - [1. Purpose and scope](#1-purpose-and-scope)
  - [2. Baseline decisions](#2-baseline-decisions)
  - [3. Document model and terms](#3-document-model-and-terms)
  - [4. Functional requirements](#4-functional-requirements)
  - [5. Security requirements (SEC)](#5-security-requirements-sec)
  - [6. Non-functional requirements](#6-non-functional-requirements)
  - [7. Out of scope for v1](#7-out-of-scope-for-v1)
  - [8. Open questions](#8-open-questions)
  - [9. Verification](#9-verification)
- [Part B: Architecture](#part-b-architecture)
  - [10. At a glance](#10-at-a-glance)
  - [11. Crates and repository layout](#11-crates-and-repository-layout)
  - [12. Core types](#12-core-types)
  - [13. Editor](#13-editor)
  - [14. Evaluation engine](#14-evaluation-engine)
  - [15. Units layer](#15-units-layer)
  - [16. Security boundary](#16-security-boundary)
  - [17. File format and persistence](#17-file-format-and-persistence)
  - [18. Toolchain, testing and packaging](#18-toolchain-testing-and-packaging)
- [Part C: Milestones](#part-c-milestones)
  - [19. Rules for every session](#19-rules-for-every-session)
  - [20. Milestone overview](#20-milestone-overview)
  - [21. Tasks](#21-tasks)
  - [22. Backlog](#22-backlog)
  - [23. Change log](#23-change-log)

## Roadmap

Seven milestones (M0 to M6) lead to v1, and larger features follow in v2 and v3. The roadmap gives the order of work, not dates, because nothing has been estimated yet.

```mermaid
flowchart TB
  subgraph V1["Version 1"]
    direction LR
    M0["M0<br/>Restart"] --> M1{"M1<br/>Editor spike"}
    M1 -->|passes| M2["M2<br/>Calculation"]
    M1 -->|fails| FB["Choose block editor,<br/>revise M3"]
    FB --> M2
    M2 --> M3["M3<br/>Editor and files"]
    M3 --> M4["M4<br/>Engineering<br/>completeness"]
    M4 --> M5["M5<br/>Report quality"]
    M5 --> M6["M6<br/>Release v1.0.0"]
  end
  subgraph LATER["After version 1"]
    direction LR
    V2["v2<br/>Plots, tables, matrices"] --> V3["v3<br/>Uncertainty"]
  end
  V1 --> LATER
```

| Stage | What you have at the end | Questions to settle first (Section 8) |
| --- | --- | --- |
| M0 Restart | A clean Rust project that opens an empty window | None |
| M1 Editor spike | A go or fall-back decision on the editor | None |
| M2 Calculation | Correct answers with units, checked against 10 worked problems; no window yet | None left: Q11, Q12, Q15 and the time limit in Q9 are settled |
| M3 Editor and files | **The first version you can use:** write, calculate, save and reopen | None left |
| M4 Engineering completeness | One of your past analyses, rewritten in the app | None |
| M5 Report quality | That analysis as a PDF fit to hand to a checker | None |
| M6 Release | v1.0.0, portable on all three operating systems | Q9 (reference machine), Q10 (macOS versions) |
| v2 | Plots, spreadsheet tables, vectors and matrices, equation systems and optimization, parameter sweeps, shared libraries, CSV and Excel import | To be planned after v1 |
| v2 or later | Symbolic math, HTML and Word export, revision history and checker sign-off (v2 to v3) | To be planned after v1 |
| v3 | Uncertainty propagation | To be planned after v1 |

Exit criteria are in Section 20, tasks in Section 21, and the full list of deferred features in Section 7.

# Part A: Requirements

## 1. Purpose and scope

Radium Notebook v1 is a cross-platform desktop app for writing engineering calculation documents: formatted text, captioned images, and live natural-notation math with units, evaluated top to bottom, with show-work display and PDF export. It runs on Windows, macOS and Linux with no installer and never uses the network. Plots and spreadsheet tables follow in v2 (Section 7).

**Goals**

1. **G1 Report-ready:** a calculation document reads as a finished report with no reformatting step.
2. **G2 Dimensionally sound:** every numeric result is unit-checked; inconsistent units are errors, never a silent wrong answer.
3. **G3 Safe to open:** opening an untrusted document cannot run code or touch files or the network.
4. **G4 Maintainable:** one hobbyist developer can understand, test and change any part of the codebase.

**Users:** the author (engineer writing an analysis) and the checker (engineer reviewing it).

**Priority key:** Must = v1 release blocker. Should = v1 target, may slip.

**ID key:** UNT-10 is a requirement (Sections 4–6), D4 is a decision (Section 2), Q9 is an open question (Section 8), and M2-T4 is a task (Section 21). IDs are stable and never reused. Outside the requirement tables, a requirement ID carries a short description in parentheses.

## 2. Baseline decisions

These decisions are fixed for v1. Changing one means updating this table and adding a line to the change log (MNT-06, decisions recorded with reasons).

| ID | Decision | Choice | Rationale | Revisit if |
| --- | --- | --- | --- | --- |
| D1 | App shell | Native window with egui; no webview | One toolchain, and nothing in the app can run JavaScript | The Fedora Wayland test (Section 21, M3) finds a blocking defect, or one appears later on Windows or Linux |
| D2 | Language | Rust throughout | Typst is available as a Rust library; no equivalent was found in Go | — |
| D3 | Document editor | Our own WYSIWYG (what you see is what you get) editor, drawn from Typst layout | No suitable native library was found. This is the main project risk (Section 13). M1 confirmed the approach on 2026-12-25 | A Typst upgrade stops carrying our span numbers, or typing in ordinary paragraphs exceeds 50 ms; fall back to the block editor |
| D4 | Math input | Our own 2D math editor, saved as one line of plain text | Natural on screen, readable in the file. The user judged entry natural in M1-T3 | Entry stops feeling natural once M3-T4 adds the full set of templates |
| D5 | Calculation | Our own numeric evaluator; no symbolic math in v1 | No mature, MIT-compatible algebra library was found | A mature MIT-compatible library appears |
| D6 | Units | Our own units layer | Units are the core engineering function | — |
| D7 | Evaluation order | Strictly top to bottom | Reads like a report; simple to reason about | — |
| D8 | File format | One `.rmath` file: a zip of versioned JSON plus images | Safe to parse, diffable, migratable | — |
| D9 | Users and platforms | Single user, desktop only | Keeps the document model, IDs and undo simple | — |
| D10 | Typesetting | Typst for both the screen and PDF | One layout engine, so the two agree | — |
| D11 | Unit entry | Units have their own slot, opened by Space after a number | A unit is never confused with a variable: m is either a meter or a mass | — |
| D12 | Math syntax | `:=` defines, `=` evaluates; a definition can also end with `=` to show its value | Familiar from Mathcad, and unambiguous | — |
| D13 | Page model | Continuous editing with page-break markers, plus a paged preview | Far simpler than reflowing text across pages while typing | — |
| D14 | License | MIT; every dependency must be compatible (no GPL) | Keeps the project open | — |

## 3. Document model and terms

A document is an ordered list of blocks plus metadata and a theme. User input is the source of truth, and every computed result is recomputed rather than saved.

| Term | Definition |
| --- | --- |
| Document | Metadata (title, number, revision, author, checker), theme, page setup, and an ordered list of blocks |
| Block | One unit of content with a stable unique ID. v1 types: heading, paragraph, list item, math region, image. A page break is a mark on the block below it |
| Math region | A block holding one math expression (stored as plain text, D4) of a given kind: definition, evaluation, or check |
| Definition | `name := expr` — binds `name` for every block below it. With `=` at the end, it also displays the value |
| Evaluation | `expr =` — displays the computed result |
| Check | A boolean condition (e.g. MS ≥ 0) displayed as pass or fail |
| Scope | Symbols visible at a block: all definitions above it, latest definition wins |
| Theme | Named styles (fonts, sizes, colors, spacing, numbering) applied document-wide |

**Evaluation pipeline** (one direction, each stage testable alone):

1. The math editor produces an editing tree, or the file reader produces the same tree from saved text.
2. The parser turns the tree into an expression, enforcing size and depth limits (SEC-05, limits on expression size, nesting and call depth).
3. The scope walk goes top to bottom and gives each region the definitions above it.
4. The evaluator computes value and dimension together, so a unit mismatch stops the region.
5. The formatter applies the display unit and number format, and the region shows a result or an error.

## 4. Functional requirements

The app shall meet the following requirements, grouped by area.

### 4.1 Editing (EDT)

| ID | Requirement | Pri |
| --- | --- | --- |
| EDT-01 | Create, open, save, save-as and close documents. | Must |
| EDT-02 | Insert, delete and reorder blocks by mouse drag and by keyboard. | Must |
| EDT-03 | Undo and redo cover all block types, including edits inside math regions. | Must |
| EDT-04 | Copy and paste blocks within and between documents; paste plain text and images from the clipboard. | Must |
| EDT-05 | Autosave to a recovery file at a fixed interval (Q9); offer recovery on next launch after a crash. | Must |
| EDT-06 | Every insert and navigation action is reachable from the keyboard. | Should |

### 4.2 Text (TXT)

| ID | Requirement | Pri |
| --- | --- | --- |
| TXT-01 | Headings levels 1–4; paragraphs with bold, italic, underline, subscript, superscript, inline code and links. | Must |
| TXT-02 | Bulleted and numbered lists, nestable. | Must |
| TXT-03 | Inline display-only math inside text. | Should |
| TXT-04 | Inline live reference to a computed value inside text (e.g. "margin is {MS}"), updating on recalculation. | Should |
| TXT-05 | Markdown syntax typed in text converts to formatting as you type (WYSIWYG): # to #### headings, \*\*bold\*\*, \*italic\*, \`code\`, - and 1. lists, \[text\](url) links. Pasted Markdown converts the same way. | Must |

### 4.3 Math entry and evaluation (MTH)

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

### 4.4 Units (UNT)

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

### 4.5 Images (IMG)

| ID | Requirement | Pri |
| --- | --- | --- |
| IMG-01 | Insert PNG, JPEG, WebP and SVG from file dialog, drag-and-drop or clipboard. | Must |
| IMG-02 | Each image has an optional caption, auto-numbered "Figure n". | Must |
| IMG-03 | Resize with locked aspect ratio; align left, center or right. | Must |
| IMG-04 | Images are embedded in the document file; no external links. | Must |

### 4.6 Layout and styling (STY)

| ID | Requirement | Pri |
| --- | --- | --- |
| STY-01 | Page setup: Letter and A4, portrait and landscape, margins. | Must |
| STY-02 | A theme sets fonts, sizes, colors and heading styles; changing it restyles the whole document. | Must |
| STY-03 | Headers and footers with fields: title, document number, revision, date, page n of N. | Must |
| STY-04 | Auto-numbered equations and sections, with cross-references that update. Equation numbers are switched for the whole document, and can be off for single equations. | Should |
| STY-05 | Regions can be collapsed in the editor and excluded from export. | Should |
| STY-06 | Title block from document metadata: title, number, revision, author, checker, date. In the Backlog (Section 22). | Should |
| STY-07 | Editing is continuous, with page-break markers showing where pages end; a paged preview matches export. | Should |
| STY-08 | An equation can have a comment, such as a reference or a remark, shown with it and its number. In the Backlog (Section 22). | Should |

### 4.7 Export (EXP)

| ID | Requirement | Pri |
| --- | --- | --- |
| EXP-01 | Export to PDF with vector text and math; text is selectable and searchable. | Must |
| EXP-02 | Exported PDF matches the on-screen layout: same page breaks and numbering. | Should |

### 4.8 File format (FIL)

| ID | Requirement | Pri |
| --- | --- | --- |
| FIL-01 | A document is one file containing JSON content and embedded assets (D8). | Must |
| FIL-02 | The schema carries a version. The app opens every older version through migrations, and refuses newer versions with a clear message. | Must |
| FIL-03 | Only user input (text, math text, styles, assets) is authoritative; cached results are recomputed on open. | Must |
| FIL-04 | Every block persists its stable unique ID. | Must |
| FIL-05 | Serialization is deterministic (stable key order and formatting) so diffs are minimal. | Should |

## 5. Security requirements (SEC)

Documents are data, never code: no path may exist from document content to code execution, file access or network access.

| ID | Requirement | Pri |
| --- | --- | --- |
| SEC-01 | No document content is ever executed or interpreted as code. Document text and math never reach Typst as markup or script, only as literal content. | Must |
| SEC-02 | Math is evaluated only by our own evaluator, from a parsed tree. Functions not in the built-in table or defined in the document are errors. | Must |
| SEC-03 | Calculation code has no file, network or UI access: it lives in a crate with no such dependency, and lint rules forbid the standard library's file, network and process modules there. | Must |
| SEC-04 | Each region has a time limit of 5 s, checked inside every loop and call of the evaluator; on breach the region shows a timeout error and the rest of the document continues. | Must |
| SEC-05 | Parse-time limits on expression size and nesting depth, and a run-time limit on call depth. | Must |
| SEC-06 | SVG images cannot run scripts or load external resources. | Must |
| SEC-07 | The app makes no network requests at all. | Must |
| SEC-09 | The app reads and writes only files the user chose, plus its own recovery and settings folder. It starts no other processes, with two exceptions: the default browser, to open a clicked link after showing its address; and on Linux, `zenity`, to show a file dialog when the desktop's dialog service is missing. | Must |
| SEC-10 | Files are validated against the schema before use; invalid input is rejected with an error, never partially loaded. | Must |
| SEC-11 | The file container is protected against path traversal and decompression bombs (size and entry-count limits). | Must |
| SEC-12 | Pasted content is reduced to the document model's own block and mark types; everything else is dropped. | Must |
| SEC-14 | Fuzz tests cover the file parser and the math parser and evaluator. | Should |
| SEC-15 | `Cargo.lock` is committed; `cargo audit` and `cargo deny` run in CI. | Should |

## 6. Non-functional requirements

These cover platforms, performance, reliability, accuracy and maintainability.

### 6.1 Platforms (PLT)

| ID | Requirement | Pri |
| --- | --- | --- |
| PLT-01 | Runs on Windows 10 and 11 (x64), macOS on Apple Silicon (versions: Q10), and Linux x64 (Fedora and Ubuntu LTS, Wayland and X11). | Must |
| PLT-02 | All document, editing and calculation logic runs and is tested without a window. | Must |
| PLT-03 | Runs without installation or administrator rights: Windows portable .exe (the same one on 10 and 11), macOS .app, Linux AppImage. Opening it needs no network access. | Must |

### 6.2 Performance (PRF)

These numbers are provisional until the reference machine is fixed (Q9).

| ID | Requirement | Pri |
| --- | --- | --- |
| PRF-01 | Cold start to an editable document in ≤ 2 s. | Should |
| PRF-02 | Full recalculation of a 200-region document in ≤ 500 ms. | Should |
| PRF-03 | Keystroke-to-screen latency ≤ 50 ms in a 50-page document. | Must |
| PRF-04 | Computation never blocks the UI thread. | Must |

### 6.3 Reliability (REL)

| ID | Requirement | Pri |
| --- | --- | --- |
| REL-01 | Saves are atomic (write temp file, then rename); a crash mid-save never corrupts the existing file. | Must |
| REL-02 | A failure in any one region or block, including a panic, never closes the app or blocks editing. | Must |

### 6.4 Accuracy (ACC)

| ID | Requirement | Pri |
| --- | --- | --- |
| ACC-01 | Numbers are stored at full double precision; display rounding never changes stored values. | Must |
| ACC-02 | A verification suite of hand-checked engineering problems passes, each to relative error ≤ 1e-12 or exactly. | Must |

### 6.5 Maintainability (MNT)

| ID | Requirement | Pri |
| --- | --- | --- |
| MNT-01 | No `unsafe` in this repo's code. Every lint exception carries a reason. | Must |
| MNT-02 | Layers depend inward only: app → layout → core. Each layer is its own crate, so the compiler enforces it. | Must |
| MNT-03 | Typst is used only in the layout crate and egui only in the app crate, so an upgrade of either touches one crate. | Must |
| MNT-04 | Core code has ≥ 90% line coverage; the units layer has property-based tests. | Should |
| MNT-05 | Linting and formatting are enforced in CI. | Must |
| MNT-06 | Architecture decisions are recorded with their reasons in Section 2, and changes to them in the change log. | Must |
| MNT-07 | Golden-file tests: reference documents whose computed output must match stored expected results. | Must |

**Withdrawn IDs:** MTH-09 (symbolic math), MTH-15 (vectors and matrices), EXP-03 and SEC-13 (HTML export), SEC-08 (webview content policy).

## 7. Out of scope for v1

These features are deferred or dropped.

| Feature | Target |
| --- | --- |
| Editable plots | v2 |
| Spreadsheet tables | v2 |
| Vectors and matrices | v2 |
| Equation systems and optimization | v2 |
| Parameter sweeps | v2 |
| Shared libraries imported from other documents | v2 |
| CSV and Excel import | v2 |
| Symbolic math (derivatives and simplify first) | v2 or later |
| HTML and Word export | v2 or later |
| Revision history, comparing revisions, checker sign-off | v2–v3 |
| Uncertainty propagation | v3 |
| Multi-user editing | Not planned |
| iOS and Android | Not planned |
| General scripting language | Not planned |
| Mathcad file import | Not planned |

## 8. Open questions

These questions are still open. The change log (Section 23) records when each of the others was settled.

| ID | Question | Options | Recommendation | Needed by |
| --- | --- | --- | --- | --- |
| Q9 | Reference machine for speed targets | Which computer the PRF numbers are judged on | To be chosen | M6-T2 |
| Q10 | macOS coverage | Which versions | Apple Silicon, current plus previous two | M6-T5 |

## 9. Verification

Every requirement is verified by Test (T), Demonstration (D), Inspection (I) or Analysis (A); every automated test is tagged with the requirement ID it verifies, which gives traceability.

| Area | Primary method | How |
| --- | --- | --- |
| MTH, UNT, ACC | T | Unit tests on core; golden-file reference documents; property-based unit tests (e.g. convert A→B→A returns A) |
| SEC | T, I | Fuzzing; a corpus of malicious documents (oversized, deeply nested, hostile SVG, zip bombs, text containing Typst code); dependency and `std` module checks on the core crate (SEC-03) |
| EDT, TXT, IMG, STY | T, D | Editing tests on core with no window; layout and hit-test tests; release demo checklist |
| EXP | D, I | PDF of each reference document reviewed against the screen |
| PLT | D | Release checklist run on Windows, macOS, Fedora (Wayland) and Ubuntu (X11) |
| PRF | T | Targets judged on the reference machine (Q9); CI benchmarks on a large reference document catch regressions only |
| MNT | I, T | Lint and license checks in CI; crate boundaries; coverage report |

The verification suite (ACC-02) begins with 10 worked problems in SI and US customary units (M2-T9). Problems from your own past analyses with known answers should join it, up to at least 20 in total.

**Expected values.** A relative error of 1e-12 cannot be checked against a report rounded to four figures. For a problem from a past analysis, the inputs come from that analysis, the expected value is calculated independently to at least 15 significant digits, and the result is then compared with the original report.

# Part B: Architecture

## 10. At a glance

Input becomes an edit in `core`, the changed regions recalculate on their own thread, and `layout` typesets the result for the screen and the PDF.

```mermaid
flowchart TB
  subgraph APP["app: window, files, threads (egui)"]
    IN["Keyboard, mouse, menus"]
    CV["Canvas"]
    FS["Open, save, autosave"]
  end
  subgraph CORE["core: no window, no files, no network"]
    ED["Editing<br/>apply(state, action)"]
    CA["Calculation<br/>parser, scope, units"]
    FM["File format"]
  end
  subgraph LAY["layout: Typst"]
    BL["Block layout<br/>and position map"]
    PG["Paged layout"]
  end
  IN -->|action| ED
  ED -->|changed document| CA
  ED -->|blocks| BL
  CA -->|results| BL
  BL -->|images and positions| CV
  ED -->|blocks| PG
  CA -->|results| PG
  PG -->|page-break markers| CV
  PG --> PDF["PDF"]
  FS <-->|bytes| FM
  FM <-->|document| ED
```

The document holds only what the user typed. Results are always recomputed, so a stale number is never saved or shown (FIL-03, only user input is authoritative).

## 11. Crates and repository layout

There are three crates (Rust's unit of compilation): `core` holds the document, math and units, `layout` typesets with Typst, and `app` draws the window with egui. Dependencies go one way: `app → layout → core` (MNT-02, layers depend inward only).

| Crate | Owns | Must not use |
| --- | --- | --- |
| `radium-core` | Document model, editing, undo, math parser, units, evaluator, number formatting, file format | egui, Typst, files, network |
| `radium-layout` | Document to Typst content, block images, position map, paged layout, PDF, bundled fonts | egui, files, network |
| `radium-app` | Window, canvas, input, panels, dialogs, clipboard, file reads and writes, threads | Typst directly |

**How the rules are enforced.** Three checks are needed, because no single one covers everything:

- **Compiler:** a crate cannot import another crate that is missing from its `Cargo.toml`.
- **`cargo deny`:** core may use only the crates on its own allow-list (`crates/core/deny.toml`). Test-only crates are left out of that check because they never ship. In the root `deny.toml`, egui is allowed only in `radium-app`, and common network crates are banned everywhere. Typst is allowed only in `radium-layout`.
- **clippy:** the file, network and process items of `std::fs`, `std::net` and `std::process` are on the disallowed list for `core` and `layout`. Clippy cannot ban a whole module, so `clippy.toml` lists each item and must be checked when Rust is updated. They are part of Rust's standard library, so they need no `Cargo.toml` entry and the first two checks cannot see them (SEC-03, calculation has no file or network access).

```text
radium-math/
  Cargo.toml              workspace, shared versions and lints
  rust-toolchain.toml     pinned Rust version
  clippy.toml             standard library items banned outside app
  deny.toml               license, source and ban rules
  crates/
    core/deny.toml        the only crates core may use
    core/src/
      doc.rs              Document, Block, Text, settings
      image.rs            image formats, size and place
      design.rs           paper, margins and themes
      numbering.rs        numbers of sections, equations and figures
      info.rs             title and other metadata, headers and footers
      markdown.rs         blocks to and from clipboard text
      edit/               Caret, Selection, Action, apply, undo
      math/               editing tree, text syntax, parser, Expr
      units/              rational, dimension, registry, conversion
      calc/               scope, evaluator, change detection, results
      numfmt.rs
      format/             JSON schema, migrations, zip container
    layout/src/
      block.rs            one block: layout_block and Positions
      text.rs, math.rs    text and math to Typst content
      image.rs            checks images, and puts one above its caption
      positions.rs        caret places in text
      picture.rs          a typeset block and its pixels
      paged.rs            typeset blocks on pages, PDF
      surround.rs         headers and footers
      world.rs            Typst's environment: bundled fonts, no files
    layout/fonts/         bundled fonts and their licenses
    app/src/
      main.rs, app.rs     start, window and menus
      canvas.rs, strip.rs the document on screen
      unit_menu.rs        units offered while typing one
      commands.rs         names and shortcuts of all commands
      calc_thread.rs, page_thread.rs   work in the background
      preview.rs          the pages as they will be printed
      export.rs           the steps of an export to PDF
      files.rs
  assets/
    icon/                 the icon as SVG, PNG, ICO and ICNS
    linux/                .desktop file, and a script that installs it for development
  tests/
    golden/               reference documents and expected results, run by core/tests/golden.rs
    golden/files/         one saved document of each file version
    malicious/            hostile files
  fuzz/                   cargo-fuzz targets
  docs/plan.md
```

## 12. Core types

These types are the contract between crates.

**Document.** Plain data, and the only source of truth.

```rust
struct Document { settings: Settings, design: Design, info: Arc<Info>,
                  blocks: Vec<Arc<Block>>, next_id: u64 }   // never without blocks

struct Block { id: BlockId, kind: BlockKind,
               starts_page: bool,        // a page break above it
               is_collapsed: bool,       // hides the section below a heading, only in the editor
               is_excluded: bool }       // calculated, but not exported
struct BlockId(u64);                     // from next_id, never reused

enum BlockKind {
    Heading { level: u8, text: Text },
    Paragraph(Text),
    ListItem { ordered: bool, depth: u8, text: Text },
    Math { row: MathRow, style: MathStyle },
    Image { image: Arc<ImageData>, style: ImageStyle, caption: Text },
}

struct MathStyle {
    numbers: Option<NumberFormat>,       // None: as the document
    show_work: bool,
    is_unnumbered: bool,                 // where the document numbers its equations
}

struct Text(Vec<Run>);                   // no empty run, and neighbors differ in format
struct Run { text: String, format: Format }
struct Format { bold: bool, italic: bool, underline: bool, code: bool,
                script: Option<TextScript>, link: Option<String>,
                inline: Option<Inline> }
enum Inline { Math(MathRow), Value(MathRow),    // the second is a plain name
              Reference(BlockId) }              // the block can be gone
```

- **A math region is one row.** Its text decides its kind: `A:=…` defines, `A:=…=` defines and shows the value, `1{ply}:=…` defines a unit, `…=` evaluates, and a comparison such as `MS≥0` checks. A unit slot after the last `=`, as in `σ={MPa}`, sets the display unit. The parser reports the kind, so it cannot disagree with the text.
- **Inline math and live values are one character** (TXT-03, TXT-04). The character is U+FFFC, which Unicode reserves for objects in text, and the format of its run says what to draw. The caret, Delete, copying and marks then need no special case. `Text::new` ensures that the character and the format always occur together.
- **Lists are flat.** Each item is a block with a depth, so every block is a leaf and a caret position never needs a path through nested blocks.
- **An image keeps the bytes of its file** (IMG-04), shared by all its copies and undo steps. `ImageStyle` is its width, in percent of the text width, and its side.
- **`Design` is how the document looks:** its paper and margins (STY-01), its theme (STY-02) and what is numbered (STY-04). It is apart from `Settings`, on which results depend, so a new theme calculates nothing again. Margins are whole micrometers and font sizes whole half points, so they are saved exactly.
- **`Info` is what the document says about itself:** its title, number, revision, author, checker and date, and the headers and footers that show them (STY-03). Each text is one line of at most 200 characters.
- **Numbers are never saved** (FIL-03, no computed results in the file). `numbering::numbers` counts them from the document, and gives each block what its references show. A reference holds a block ID below `next_id`, so a new block never becomes its target by accident.
- **A caption is edited like any text,** but never joins the text of another block. Backspace in an empty caption deletes the image, and copying with nothing selected copies the image.
- **IDs are counters,** which is enough for a single user. Pasted blocks get new IDs (FIL-04, stable block IDs).
- **Undo is snapshots.** Blocks are shared through `Arc` (a reference-counted pointer), so a snapshot copies only a list of pointers. One mechanism covers every block type (EDT-03, undo across all blocks).
- **A collapsed section** (STY-05) is a mark on its heading. `Document::hidden` works out which blocks it hides, and after every action the ends of the selection are not among them.

**Math editing tree.** What the caret moves through mirrors what is on screen.

```rust
struct MathRow(Vec<MathNode>);
enum MathNode {
    Char(char),
    Frac { num: MathRow, den: MathRow },
    Root { index: Option<MathRow>, body: MathRow },
    Script { sup: Option<MathRow>, sub: Option<MathRow> },
    Paren(MathRow),
    Unit(MathRow),                                         // the unit slot
    Big { op: BigOp, var: MathRow, from: MathRow, to: MathRow, body: MathRow },
}
```

An unfinished expression, such as an empty denominator, is a valid tree. It shows an incomplete error until it is filled in. Limits (SEC-05, size and nesting) are 10,000 nodes and 64 levels.

**Math text.** A tree is saved as one line, and reading it gives the same tree back.

| On screen | Text |
| --- | --- |
| Fraction, power, subscript | `(a+b)/(2*c)`, `x^2`, `σ_max` |
| Unit slot | `12{kN}`, `5{W/(m^2*K)}` |
| Roots | `√(x)`, `√[3](x)` |
| Sum, integral | `∑(i;1;10;i^2)`, `∫(x;0{m};L;w*x)` |

- **Grouping:** parentheses beside `/`, `^` or `_` only group, and are not on screen. A numerator with a power is grouped too: `(x^2)/c`.
- **Greek letters** are saved as themselves, not by name, so that a tree with an unfinished name is read back unchanged.

**Refused readings.** The parser refuses text whose meaning would not be clear on screen, and says what to type instead:

- multiplication without `*`, such as `2x` or `2(a+b)`;
- a power directly after a unit slot, because (2 in)² without its parentheses looks the same as 2 in²;
- a power directly after a fraction.

**Quantities.** A quantity is a magnitude in SI units plus a dimension: seven exponents, one per SI base dimension. The exponents are fractions so that √(m²) works.

```rust
struct Quantity { si: f64, dim: Dimension, temp: TempKind }
type Dimension = [Ratio<i32>; 7];     // exponents of length L, mass M, time T, current I,
                                      // temperature Θ, amount N, luminous intensity J
enum TempKind { Ordinary, Absolute, Difference }  // Absolute: °C or °F; Difference: Δ°C or Δ°F
```

Exponent arithmetic uses the checked operations (`checked_add` and so on), and overflow is an error. With the plain operators, an `i32` overflow wraps silently in a normal release build and would give a wrong dimension.

**Results.**

```rust
enum RegionResult {
    Value(Quantity),                      // of a definition or an evaluation
    Function(Arc<Function>),              // a definition with parameters
    Check(bool),
    Error(MathError),                     // a code and a plain-language message
    Blocked { by: BlockId, name: Name },  // `by` holds the error itself
}
```

## 13. Editor

Typst draws the page, and core decides what every key does.

### 13.1 The main risk

No existing native Rust editor with in-place formatting and 2D math was found, so this one has to be written. M1 showed that the approach works, with the gaps listed below.

**The hook.** Every glyph Typst draws carries a span (a number identifying its source) and a character offset. If each text run and math node gets its own span, every glyph can be traced back to a position in the document.

**The weak point.** Typst's constructor for numbered spans is private. The public alternative, `Span::from_raw`, is documented as being only for numbers Typst itself produced, and warns that misuse may panic. M1-T1 tested this with Typst 0.15.1: our own numbers survive paragraph layout, and every glyph traced back to its text across line wraps, bold runs, ligatures and accents. M1-T3 found the same for math: characters, stretched parentheses and fraction bars all keep their numbers.

**Limits found in M1-T1:**

- **Offsets are 16-bit.** Typst reports 0 for an offset above 65,535 bytes, so a longer run is split into pieces, each with its own span.
- **Raised accents** are drawn as a separate text item on a shifted baseline. A line cannot be recognized by baseline alone.

**Limits found in M1-T3:**

- **Math has no offsets.** Typst resets the offset to 0 in math, so every character needs its own span.
- **Neighboring carets can share a place.** The end of a unit and the position after it would coincide, so a unit has a 1.5 pt gap on each side. Where caret heights overlap, as in a power beside its base, a click goes to the caret whose middle is nearest.

**Decision, 2026-12-25 (M1-T5): go.** Build the WYSIWYG editor on Typst layout.

- **Rationale:** carets, line breaks and math entry passed, and so did typing speed in ordinary paragraphs and math.
- **Gaps accepted by the user:** typing speed in a three-page paragraph on Windows, Wayland outside WSL, macOS on a real machine, and real input methods. Section 21 gives the details under M1-T5.
- **Revisit if** the Wayland test fails, or typing in a long paragraph feels slow.

**The fallback.** If the approach fails later, use a **block editor**: the page still looks typeset, but clicking a block opens it as text with a live preview. It needs no glyph-to-position map, and everything outside the editor stays the same.

### 13.2 Core side

`edit::apply(&State, Action) -> State` is a pure function. `State` is the document plus a selection, and an `Action` is something like insert text, delete, move or toggle bold. All editing behavior is tested here with no window (PLT-02, logic tested without a window).

- **Caret.** A block's position in the document, plus a place in it: a byte in text, or a path down the math tree. A selection is two carets. One that spans several blocks always covers a math block whole.
- **Undo.** `History` keeps up to 1,000 earlier states. Typing is undone word by word, and moving the caret is not a step.

- **Format of typed text.** It takes the format of the first character it replaces, or otherwise of the character before the caret. A link grows only when typing inside it. Switching a mark such as bold with nothing selected applies to the text typed next.
- **Tab in paragraphs and headings** types a tab character, the only control character that text can hold. It replaces selected text, but does nothing while several blocks are selected, because typing would replace them all. In lists and math, Tab keeps its other meanings.
  - **Decision, 2026-12-30:** every tab is 20 pt wide, the same as a list level. Shift+Tab removes a tab right before the caret, and otherwise does nothing.
  - **Rationale:** Typst has no tab stops. With this width, a paragraph that starts with a tab lines up with the text of a list.
  - **Accepted gap:** tabs do not line up columns after texts of different lengths.
  - **Revisit if** documents need columns before tables exist.
- **Input methods (IME).** An IME, used for Asian and some accented text, sends unfinished text (the preedit) and then the final text (the commit). The preedit is drawn but never enters `State`, so cancelling it needs no undo. Wayland repeats the preedit, even an empty one, whenever the caret moves on screen, so only a changed preedit scrolls to the caret.

### 13.3 Layout side

For each block, `layout_block(content, pixels_per_pt)` returns a picture and the caret positions in it.

```rust
struct BlockContent<'a> { kind: &'a BlockKind, number: Option<u32>, outcome: &'a Outcome }
struct BlockLayout { picture: Picture, positions: Positions }

impl Positions {
    fn caret_rect(&self, at: &Place) -> Option<CaretRect>;   // where to draw the caret
    fn hit(&self, point: Point) -> Place;                    // where a click lands
    fn vertical(&self, from: &Place, x: f64, direction: Direction) -> Option<Place>;
    fn line_edge(&self, from: &Place, end: bool) -> Place;   // Home and End
    fn areas(&self, covered: &Covered) -> Vec<Area>;         // the selected part
}
```

`number` is the number of a list item, and `outcome` is what the calculation says about a math block: a result, a check, an error, or that it is still pending. `Picture` holds the typeset block and draws any range of its pixel rows.

- **Containment** (REL-02, a failure stays in its block): `layout_block` and `Picture::draw` catch a Typst error or panic and return it as a message. The canvas shows the message in place of the block, and the block can still be edited.
- **Gaps to fill.** Some places need explicit handling. An empty paragraph, or one with only invisible characters, gets a no-break space, which draws nothing but gives the caret a line. Spaces at a line end keep their glyphs but have zero width, so their width comes from the font. A tab is drawn as a space of fixed width, which gives it a glyph like any letter. Empty math slots are drawn as small boxes.
- **Neighboring math positions** can fall on the same spot, for example after the last symbol under a root and after the root itself. A gap of 1.5 pt after roots, units and integrals keeps them apart, so that a click can reach both.
- **Line wraps.** The position at a wrap has two places on screen, so `TextCaret` also records a side: line end or line start.
- **Vertical movement** (Up, Down, Home, End) depends on line breaks, so `app` asks the positions for the target and sends core a `Select` action.

### 13.4 Canvas and page breaks

- **Canvas.** The app draws block images in a scrolling column, then the caret and selection on top. Only blocks near the visible area are laid out as images. A layout is reused until the block, its number, its outcome or the screen scale changes. A block taller than the window is drawn as a strip: its visible rows and a margin, without the text outside them (M1-T4).
- **Heights.** A block that has not been laid out yet gets a guessed height. The app measures these blocks a few milliseconds per frame, and scrolls by the difference when a block above the window changes height, so what is visible stays in place.
- **Keystroke budget** (PRF-03, ≤ 50 ms per keystroke). A keystroke lays out only the block being edited, on the UI thread. Calculation, page breaks and other blocks follow from background threads.
- **Page ends** (STY-07, continuous editing with page markers). A background thread puts the document on pages (`page_thread.rs`). It keeps the typeset blocks, so an edit typesets only what it changes. Until it is done, the canvas shows the marks of the last pages, each with its block.
- **Our own pages** (`paged.rs`, decided in M5-T5). Typst typesets each block, by the same function as for the canvas, and we stack the blocks on pages. A line then cannot break differently on screen and on paper (EXP-02), and each page begins at a known place in the document. Typst could make the pages itself, but would tell neither. The rules:
  - A paragraph is cut only between lines, with at least two on each side.
  - Math and images with their captions stay in one piece. Math taller than a page is cut at its widest gap, and an image too tall for its caption shrinks, so nothing is lost.
  - A heading stays with the beginning of what follows it.
- **The PDF** (EXP-01) is made from the same pages as the preview. An export first waits for the pages, then tells how many errors and failed checks there are, and keeps those pages while the user chooses a file. The file is replaced safely, like a saved document. It has no date in it, so the same document gives the same bytes.
- **Page breaks of the author** are a mark on the block below. It moves with that block, and Backspace at its start takes it away.
- **Numbering.** Core assigns heading, figure and equation numbers and passes them to Typst as text, so a block looks the same alone or in a page.

### 13.5 Wide equations

An equation wider than the text breaks onto further lines, because Typst alone would let it run off both sides of the page.

- **Decision, 2026-12-25 (was Q16):** break automatically before an operator that is outside fractions, roots and parentheses: `+`, `−`, `=`, a comparison or a multiplication sign. Later lines are indented.
- **Which operator:** the last one that fits, but not a multiplication sign if a break at another operator fills at least half the line. A product then stays together.
- **Rationale:** it needs no action from the author and keeps the text size. The breaks are chosen from the expression, its result and the text width only, so the canvas and the page break alike (EXP-02, PDF matches screen).
- **Accepted gap:** a single fraction, root or pair of parentheses wider than the text still runs past the right edge.
- **Revisit if** that happens often in M4, when show-work lines (MTH-10) make equations longer.

### 13.6 Math entry

- **Keys.** Space after a number, `)` or a fraction opens the unit slot (D11). `/` starts a fraction, `^` a power, `_` a subscript. Greek letters are typed by name, and convert when the name ends.
- **`:` types `:=`.** An `=` typed after it is ignored, and Backspace removes both characters. This applies to the first `:` outside any structure.
- **`=` finishes the entry.** It goes to the end of the block, wherever the caret is, so `F/A=` needs no arrow key to leave the fraction. If an `=` is there already, only the caret moves. Right after `<`, `>` or `:` it completes that sign instead.
- **Space after the last `=`** opens a unit slot for the result (UNT-03, author-set display unit). The number is drawn between the `=` and the slot, and has no caret positions. A wrong or unfinished unit is reported at its own region and hides the number, but the value stays available below. Backspace at the start of the slot removes it, and the default unit returns.
- **Structures by name.** `sqrt(`, `cbrt(`, `nthroot(`, `sum(` and `int(` insert the structure. Tab goes to the next empty part, or out of the structure if there is none.
- **Subscripts end by themselves.** A subscript can hold only letters, digits and commas, so any other key continues after it: `sigma_max:=`. A power stays open, because it can hold a sum.
- **Units are suggested** while one is typed. Up and Down choose, Tab takes the first or chosen one, and Enter takes only a chosen one. So `5 m` followed by Enter stays 5 m.
- **Appearance.** Units are upright and variables italic, and the two never share names.
- **Text syntax.** In files, on the clipboard and in tests, a row is one line of text: `sigma_max := F/A + 3.4{in}*k`. Writing and rereading a row gives the same row, checked by property tests (tests on many randomly generated inputs).
- **Parser.** One parser turns a `MathRow` into an `Expr`, the tree the evaluator uses. Multi-letter names are allowed, so multiplication is always explicit: `F*A`, never `F A`.

### 13.7 Markdown and links

- **Typed Markdown** (TXT-05, Markdown converts as you type). The rules are in `edit/shortcut.rs`. Each conversion is an undo step of its own, so one Undo brings back the typed characters. A `*` directly after a letter or digit is not Markdown, so `2*3*4` stays as typed.
- **The clipboard holds Markdown** (EDT-04, copy and paste), with two extensions: a math block is a line `$$…$$` in the math text syntax, and `<u>`, `<sub>` and `<sup>` mark underline and scripts. Copying within one block of plain text gives exactly those characters.
- **Pasting.** The app remembers what it copied last, so pasting it back loses nothing. Any other text is read as Markdown: as in standard Markdown, single line breaks join lines, and a blank line starts a new block. Content without a type in the model becomes plain text or is dropped (SEC-12, paste reduced to the model). Text over 4 MB is refused, and so is a paste that would bring the document over 100,000 blocks, which could not be saved.
- **Pasting into math.** A single line must be math in the text syntax. Otherwise nothing changes, and a message says why.
- **Links** (SEC-09, no other processes except the browser). Clicking a link puts the caret in it, and a bar below the document then shows its address, with buttons to open and to change it. Only http, https and mailto links open.
  - **Decision, 2026-12-26:** start the browser through the system's own launcher (`xdg-open` on Linux, `open` on macOS, `rundll32` on Windows), without a shell and without a new crate.
  - **Rationale:** a crate for this would do the same. The address is checked again just before.
  - **Revisit if** a supported system has no such launcher.

### 13.8 Show-work

`calc/work.rs` in core turns the expression into another math row with values in place of names. Layout draws it between the expression and the result, so spacing and line breaks are those of ordinary math.

- **Decision, 2026-12-30 (was Q6):** every name is replaced once, by its value with units. A value that the author typed, such as `A := 2.50 in²`, appears exactly as typed. A calculated one appears as at its own definition, in the same unit and number format.
- **Rationale:** a reader can check each line from the lines above it, and sees the same digits in both places.
- **A redefined unit:** if the document defines the unit again between the value and its use, the value appears in the unit chosen for its result or in the default unit. Live values (Section 13.9) do the same.
- **Not replaced:** π, e, function names, and the variables of sums, integrals and roots.
- **Size limit** (SEC-05). Work of more than 10,000 characters is left out, and is not built further than that. The result still appears.
- **Rounded on screen only.** The result comes from the full values (ACC-01), so the last digit can differ from what the shown values give.
- **Parentheses** are added around a value where the meaning would change without them, as in `(2 m)²`.
- **Per region:** Ctrl+Alt+W, or the Format menu. A definition that does not show its value yet gets an `=` at its end.
- **Revisit if** the past analysis that closes M4 is written differently.

### 13.9 Math in text

- **Typing.** `$F/A$` in text becomes math that is only shown (TXT-03, inline math). `{MS}` becomes the value that MS has at that place, and follows every recalculation (TXT-04, live values). One Undo brings back what was typed. Text such as "from $5 to $6" stays as it is.
- **Syntax.** Both use the text syntax of `math::text`, and Greek letters are typed by name. Ctrl+Shift+M opens a dialog for the same, and changes the math at the caret if there is any.
- **A live value** looks as at its own definition, in the same unit and number format. Built-in constants such as `{g_0}` work too. A name without a value stands there in red with a question mark, and the bar below the document says why. While it is being calculated, the name is gray (MTH-12, never stale values).
- **Layout.** Each stands in a Typst box, so it never breaks across lines. `positions.rs` treats it as one wide letter.
- **On the clipboard,** math is written as `$…$` and read back. A live value is written as `{MS}`, but read as plain text, because other programs use braces too. Pasting within the app keeps both. LaTeX stays plain text.
- **Accepted gap:** inline math wider than the text runs past the right edge.

## 14. Evaluation engine

The engine walks regions once, top to bottom, and recomputes a region only when its own input or a result it reads has changed. One mechanism gives correct results and incremental recalculation (MTH-04, strict order; MTH-06, automatic; MTH-07, incremental).

- **Scope.** An ordered map from each name to its latest definition above the current region.
- **Change detection.** Each region remembers its own input and what it found for each name it read. If these are the same, its result is used again. If a definition is edited but its value stays the same, nothing below it is evaluated again.
- **Errors.** A failed definition enters the scope marked failed. Regions that use it show as blocked, never with a stale value (MTH-12, errors in plain language). Each names the block with the original error, not the nearest one in the chain. A definition with a syntax error also blocks its name, so an earlier value cannot take its place.
- **Functions** (MTH-08, user-defined functions). `f(x):=…` captures what its body uses at the place of the definition, so a later definition of the same name does not change `f`, and a function cannot call itself. An unknown name or unit is reported at the definition. Units are checked at every call, and an error there starts with "In f:".
- **Numeric methods** (MTH-16, integrals, sums and roots). Integrals use adaptive quadrature, which refines the interval where the error is largest. Roots use Brent's method, which keeps the root bracketed throughout. Failing to converge is an error. The code is in `calc/numeric.rs`.
  - **Decision, 2026-12-30 (was Q13):** the tolerance is fixed at 1e-12. For an integral it is relative to ∫|f| dx, where f is the integrand. For a root it is relative to the root itself, and in practice as exact as an `f64` allows.
  - **Rationale:** a root measured against its search interval, as first planned, would lose accuracy when it is much smaller than the interval.
  - **Rounding inside the function,** 2026-12-30: 1 − cos(x) near 0 has fewer than 12 correct digits, so its integral can never reach 1e-12. If halving no longer reduces the error, an estimated error of up to 1e-9 is accepted. Anything larger is still an error.
  - **Roots** are written `root(f, x, a, b)`, where f must have different signs at a and b. A function that jumps over zero, or is infinite there, has no root and gives an error. One that is only very steep there, as ∛x is at 0, has one: unlike at a jump, it is much larger a little further away. With several roots in the interval, one of them is found.
  - **Values too small for an `f64`,** 2026-12-30: far from its peak, exp(−x²) is rounded to zero. In an integral or sum such a value counts as zero, and `Quantity` carries a bound on what was lost. Adding, scaling and whole powers pass the bound on. Any other use of the value, such as a root, a logarithm or dividing by it, is an error. The result counts only if everything lost is at most 1e-12 of ∫|f| dx, or of the sum of all |terms|.
    - **Rationale:** always counting it as zero could be silently wrong. ∫ (exp(−(x+30)²))^0.01 dx from 0 to 10 is 1.96e-4, but would give 0. Numbers with a larger range would avoid the problem, but need their own version of every function.
  - **Limits** in °C or °F make the variable a temperature too, and dx then counts as a difference in K.
  - **Accepted gap:** an integral is judged from samples, at least 168 of them. A peak much narrower than their spacing can be missed without an error.
  - **Revisit if** a real analysis needs infinite limits, a looser tolerance, or has such a peak.
- **Time limit** (SEC-04, per-region limit). Evaluation runs on its own thread (PRF-04, UI never blocked). Every step of the evaluator checks a deadline and a "newer edit arrived" flag, so a slow region ends as a timeout error. A timeout is not remembered, so the region is tried again at the next calculation. The app passes in the clock, because tests need one they control. The limit is 5 s per region (decided 2026-12-25, was part of Q9). Revisit if a real calculation needs longer.
- **Showing results.** After an edit, the window waits up to 10 ms for new results, so most never flicker. After that, every region from the edit down shows "…" until they arrive, never an old value (MTH-12). A newer edit cancels the calculation in progress.
- **Size limits** (SEC-05). The parser limits expression size and depth. The evaluator allows 1,000 steps inside each other, counted through all calls, and 64 functions that build on each other. A limit on calls alone is not enough, because each body can be deep. The calculation thread has a 16 MB stack; 1,000 steps need about 5 MB in a debug build.
- **Panics** (REL-02, one failure never closes the app). Each region runs inside `catch_unwind`, which turns a panic into an error result.

`catch_unwind` needs release builds to keep `panic = "unwind"`. It cannot catch a stack overflow, which is why the depth limits are Must.

## 15. Units layer

Every quantity is held as an SI magnitude plus a dimension, so mixed compatible units need no special handling: 2 m × 3.4 in becomes 2 × 0.08636 = 0.17272 with dimension L², displayed as 0.17272 m² (UNT-10, automatic conversion).

**Unit registry.** Each unit has a name, symbols, dimension, factor, an optional offset, and whether SI prefixes apply. The factor is an exact fraction where the definition is exact, such as 1 in = 127/5000 m (UNT-08, exact factors). It becomes an `f64` only when used. Factors with π (degree, rpm) mark it separately.

**User-defined units** (UNT-09). `1 ply := 0.005 in` defines a unit for every block below it, as a definition does for a name.

- Units and names are kept apart, so `ply` can also be a variable.
- A built-in unit cannot be redefined. A defined unit takes no SI prefix, is larger than zero, and has no offset.
- A definition with a mistake, such as `2 ply := 5 mm`, blocks the unit below it, so an earlier meaning is not used by mistake.
- The parser cannot know these units, so it keeps the names, and the evaluator looks them up. A changed unit then recalculates only what uses it.

**Dimension rules.** Here a and b are operands, n is an exponent or root index, f is a function, and x is its variable.

| Operation | Rule |
| --- | --- |
| a + b, a − b, comparisons, min, max | Dimensions must be equal |
| a × b, a ÷ b | Exponents add or subtract |
| aⁿ | If a has a dimension, n must be a constant rational |
| √a, ⁿ√a | Exponents divide by the root index |
| trig, exp, ln, log, hyperbolics, floor, ceil, round | Argument must be dimensionless |
| abs | Keeps the argument's dimension |
| ∫ f dx | Dimension of f times dimension of x; limits must match x |
| sum | Every term has the same dimension |
| root(f, x, a, b) | Dimension of x; a and b must match, and f can have any dimension |

**Exponents.** The exponent n is read from the expression tree as an exact fraction, not from an `f64` result, because 1/3 has no exact `f64` value.

- **Decision, 2026-12-25 (was Q15):** if a has a dimension, n must be written as numbers, as in `L^2` or `L^(1/3)`. A defined name is an error there, even if its value is a whole number.
- **Rationale:** it is simple, and named exponents can be added later without breaking documents.
- **Revisit if** a real analysis needs a named exponent on a quantity with units.

**Rounding functions.** floor, ceil and round refuse a value with units, because the answer would depend on the unit: 3.5 in rounds to 4 in, but as 0.0889 m it rounds to 0. Write `round(L/(1{in}))*1{in}` instead.

- **Decision, 2026-12-25:** floor and ceil treat a value as whole if it is within 1e-12 of a whole number, relative to its size and never more than 1e-6.
- **Rationale:** in `f64`, 0.3 m ÷ 0.1 m is 2.9999999999999996. Without this rule its floor would be 2, a silent error of one whole bolt or ply.
- **Accepted gap:** a rounding error beside zero cannot be told from a real small value, so `ceil` of a difference that should be zero can give 1. `round` has no such rule, so a value that should be exactly halfway can round either way.
- **Revisit if** a real analysis needs a different tolerance.

**No silent infinities or zeros.** A result that is infinite, undefined, or rounded to zero because it is too small for an `f64` is an error. tan(90°) is an error too, although its `f64` value is a large number. Integrals and sums allow values rounded to zero if they provably do not matter (Section 14).

- **Accepted gap, 2026-12-25:** cos(90°) gives 6e-17 and sin(180°) gives 1e-16, not 0, because π has no exact `f64` value. So 1/cos(90°) gives 1.6e16 with no error.
- **Rationale:** changing results near zero to exactly zero would also change real small values.
- **Revisit if** such a result appears in a real document.

**Checks** compare values exactly as calculated, with no tolerance. Document > List of checks shows each one beside the page with its state, and a click goes to it (MTH-14, checks with a summary). A check that is unfinished, wrong, blocked or still being calculated is listed as such and never counts as passed.

**Angles** (UNT-07, radian dimensionless). Degree is a unit with factor π/180, so sin(30°) needs no special case.

**Offset temperatures** (UNT-06, absolute versus difference). °C and °F values are marked absolute. Δ°C and Δ°F values are marked as differences, and stay so when added to each other or multiplied by a plain number. Any other product is ordinary.

- absolute − absolute gives a difference; absolute + difference gives an absolute;
- absolute + absolute is an error;
- in ×, ÷ and powers, an absolute temperature is an error, whose message offers K or Δ°C;
- `kelvin(T)` turns an absolute temperature into an ordinary value in kelvin, for formulas such as p = ρRT (pressure p, density ρ, gas constant R, temperature T);
- K and °R values are ordinary. Adding one to an absolute temperature treats it as a difference, but subtracting one is an error, because in 20 °C − 293.15 K the second value could be a temperature or a difference. This includes calculated values, as in T − q·L/k (heat flux q, thickness L, conductivity k), which is written kelvin(T) − q·L/k;
- a value below absolute zero is an error.

**Decision, 2026-12-25 (was Q12):** an error in ×, ÷ and powers, `kelvin(T)`, and the rules for K and °R.

- **Rationale:** converting to kelvin silently is right for p = ρRT but wrong for a thermal strain α·ΔT (expansion coefficient α, temperature change ΔT), where a ΔT typed as 20 °C would become 293.15 K with no error. That breaks G2 (never a silent wrong answer).
- **Revisit if** these errors stop correct formulas often in M4.

**Default display** (UNT-04, default unit system). Each unit system has a table of preferred display units by dimension. A dimension that is not in the table is shown in base units: kg, m, s or lbm, ft, s. The default number format is 4 significant figures, fixed from 0.001 up to a million and engineering notation beyond. Some dimensions are shared by different quantities: torque and energy are both force × length, and Hz, rad/s and rpm are all 1/time.

- **Decision, 2026-12-25 (was Q11):** the defaults are neutral, N·m or lbf·in and 1/s. J and Hz appear only when the author picks them.
- **Rationale:** it is small and predictable. The alternative is to track angle as a separate tag.
- **Accepted gap:** an author can still choose Hz for an rpm value, and 60 rpm in Hz reads 6.283 Hz, not 1 Hz.
- **Revisit if** that mistake appears in a real document.

## 16. Security boundary

Untrusted bytes enter in exactly three ways: opening a file, pasting, and importing an image.

| Threat | Control | Req |
| --- | --- | --- |
| Document text run as Typst code | Content is built as Rust values with text as literal strings; no document text is ever parsed as Typst source | SEC-01 (nothing executed) |
| Typst reads files or packages | Our Typst environment (`world.rs`) serves bundled fonts and this document's own images, and refuses everything else | SEC-06 (SVG isolation), SEC-07 (no network) |
| Runaway calculation | Time, size and depth limits (Section 14) | SEC-04 (time limit), SEC-05 (size limits) |
| Malicious file | Zip limits on entry count and size; entry names checked against a fixed layout; everything parsed into typed structs before the open document is replaced | SEC-10 (validate first), SEC-11 (zip limits) |
| Malicious image | The format is read from the first bytes, and more than 50 million pixels are refused before decoding. This is checked at import and again at each layout, which covers opened files | SEC-06 |
| SVG with another image or an SVG bomb inside | An SVG with a `data:` image or XML entities is refused, and so is a compressed one. Typst's SVG reader stops at a fixed number of elements | SEC-06 |
| SVG that links to another file | Typst rejects URLs and absolute paths but does ask our environment for relative ones, so `world.rs` must refuse them. A hostile SVG in the test corpus covers this | SEC-06 |
| Hostile paste | Reduced to the model's own block and mark types | SEC-12 (paste reduced) |
| Panic in layout | `catch_unwind` per block; the block shows an error box and stays editable | REL-02 (failures contained) |

## 17. File format and persistence

A document is a `.rmath` zip with a fixed layout, written so that the same document always gives the same bytes (FIL-01, one file; FIL-05, deterministic).

```text
example.rmath
  manifest.json     { "format": "radium-math", "schemaVersion": 3, "appVersion": "0.1.0" }
  document.json     metadata, settings, theme, page setup, blocks
  assets/7.png      named after the block that first uses the image
```

- **Our own zip code** (`format/archive.rs`), on bytes in memory. Nothing is compressed, so a small file can never unpack into a huge one (SEC-11, zip limits). The reader accepts only a file that is byte for byte what the writer gives, so other programs can open a document but not repack it.
  - **Decision, 2026-12-26:** write this instead of using the `zip` crate.
  - **Rationale:** `zip` 8.6.0 has 8 security advisories that are fixed only in 9.x, and 9.x brings crates into core that call the operating system. Our code could not reach those faults, but the audit check would have needed 8 exceptions. The format needs only about 100 lines.
  - **Images need no compression** (M5-T1): PNG, JPEG and WebP are compressed already. Revisit if documents with large SVG files become too large.
- **The manifest comes first,** uncompressed, in every version. An older app can then always read the version, whatever follows it (FIL-02).
- **Limits.** 100 MB for a file, 32 MB for `document.json`, 100,000 blocks, and 900 images of 64 MB together. An image that does not fit is refused when it is inserted, so that the document can always be saved.
- **All or nothing** (SEC-10). The file is read into its structs, and every rule of the document model is checked, before the open document is replaced. An unknown field is an error.
- **Images** are in `assets/` since version 3. Each is stored once, named after the first block that shows it. A file with a missing, unused or wrongly named image is refused.
- **Readable math.** Math is stored in its text syntax, so diffs are readable.
- **Separate structs.** The file has its own structs, apart from the in-memory model, so the model can change without changing the format.
- **Versioning** (FIL-02). Each schema version that changes what older files mean adds one migration function with a golden test (a stored reference with a known correct result). A version that only adds optional fields needs no function, because the new structs read the old files. Version 2, which covers all of M4 (approved 2026-12-30), adds only such fields, with one exception: it uses U+FFFC for inline math. `upgraded_from_1` in `format/schema.rs` removes that character from the text of older files. Version 3 covers all of M5. Newer versions are refused with a message.
- **Atomic saves** (REL-01). A save writes a temporary file in the same folder, flushes it, reads it back to check it, then renames it over the target. It keeps the permissions of the old file, and follows a link to the file it stands for. A read-only file is not replaced.
- **Unsaved changes** (EDT-01, open and save). New, Open, Quit and the window's close button ask first. The document counts as changed when it differs from what is in the file, so undoing back to the saved state clears the mark. After "Don't save" and Open, the changes are given up only once a file is chosen, and only if nothing was edited meanwhile.
- **Opening with the app.** The first argument on the command line is a file to open. Operating systems open a double-clicked document this way, except macOS (M6-T5 packaging).
- **Tutorial.** `examples/feature-tour.rmath` is built into the app. The Tutorial button, or F1, opens a fresh copy of it. It can be edited, but its changes do not count as unsaved work, so nothing asks about them and no recovery copy is made. Saving it to a file makes it an ordinary document.
- **Autosave** (EDT-05, autosave and recovery). While there is unsaved work, a copy goes to the app's data folder every 30 s. One left by a crash is offered at the next start.
  - **Folder** `recovery`, readable only by the user: in `~/.local/share/radium-math` on Linux, `~/Library/Application Support/Radium Math` on macOS, and `%LOCALAPPDATA%\Radium Math` on Windows.
  - **Slots.** Each running copy of the app owns a numbered slot: a lock file, and the document next to it. The operating system frees the lock when the app ends, in whatever way. A free slot that still holds a document was therefore left by a crash.
  - **A restored document has no file** until the user saves it, so it never replaces a newer original unasked. The original's path is only shown.
  - **The copy is deleted** when the work is saved or given up.
  - **Decision, 2026-12-25 (was part of Q9):** every 30 s while there are unsaved changes.
  - **Rationale:** a crash then costs at most about 30 s of work, for very little disk use.
  - **Revisit if** a crash loses work that was hard to repeat, or a large document makes the writes noticeable.
- **File dialogs on Linux.** `rfd` asks the desktop's dialog service first, and starts the separate program `zenity` if that service is missing.
  - **Decision, 2026-12-25 (was Q14):** allow `zenity` as a named exception to SEC-09 (no other processes).
  - **Rationale:** it only picks a path and never receives document content. The alternative, `rfd`'s GTK backend, adds the GTK library to the AppImage.
  - **No dialog.** `rfd` reports a missing dialog like a cancelled one. The app takes it as missing if its window never lost the keyboard meanwhile, and says so.
  - **Revisit if** `rfd` drops `zenity`, or it is found to be missing on Fedora or Ubuntu.

## 18. Toolchain, testing and packaging

The crates below are the approved list; anything else needs your approval. `cargo deny` checks licenses for the whole tree.

| Purpose | Crate | License | Used in |
| --- | --- | --- | --- |
| Typesetting, images, PDF | typst 0.15.1 family (pinned exactly): typst, typst-layout, typst-render, typst-pdf | Apache-2.0 | layout |
| Window and controls | eframe, egui 0.38.1 | MIT or Apache-2.0 | app |
| File dialogs | rfd 0.18.0 | MIT | app |
| Image sizes, and pasted images as PNG | image 0.25.10, which Typst uses too | MIT or Apache-2.0 | layout |
| Atomic saves | tempfile 3.27.0 | MIT or Apache-2.0 | app |
| JSON | serde, serde_json | MIT or Apache-2.0 | core |
| Exact fractions | num-rational 0.4.2, without its default features. It uses num-integer and num-traits | MIT or Apache-2.0 | core |
| Caret steps over whole characters | unicode-segmentation | MIT or Apache-2.0 | core |
| Pasted Markdown | pulldown-cmark | MIT | core |
| Property tests (dev) | proptest | MIT or Apache-2.0 | core |

- **Crates used by these** are listed one by one for core, in `crates/core/deny.toml`. The user approved those of serde, serde_json and pulldown-cmark on 2026-12-26.
- **Versions** are the latest on crates.io on 2026-12-24 where shown. egui 0.38.1 needs Rust 1.95 or later; `rust-toolchain.toml` pins 1.101.0.
- **egui drawing:** `wgpu`, egui's default, which uses DirectX 12, Metal or Vulkan. Revisit if graphics defects or slow startup appear; the alternative is `glow` (OpenGL).
- **Tools:** rustfmt, clippy, cargo-deny, cargo-audit, cargo-llvm-cov (coverage), cargo-fuzz.
- **Fonts** (chosen in M1-T5) are bundled as files, each with its license text. Licenses must allow redistribution, and GPL fonts are excluded (D14, MIT-compatible only).
  - **Text:** New Computer Modern 10, in Book, Book Italic, Bold and Bold Italic. Book is slightly heavier than Regular. GUST Font License.
  - **Sans text,** for themes: New Computer Modern Sans 10, in Book, Book Oblique, Bold and Bold Oblique, version 8.1.1 from CTAN. GUST Font License.
  - **Math:** New Computer Modern Math, Book weight, in every theme. GUST Font License.
  - **Code:** DejaVu Sans Mono. Bitstream Vera license.
  - **Rationale:** in a rendered comparison, the user preferred New Computer Modern to Libertinus Serif and STIX Two. Its text and math match.
  - **Not the Regular weight:** `NewCM10-Regular` is under the GPL version 3 with exceptions for embedding. The `fonts` feature of typst-assets includes that file, so the feature stays off and the files are in `crates/layout/fonts/`.
  - **No Asian font:** Noto Sans JP was only for testing. Revisit if a user needs Asian text.
- **Not covered yet:** building the `.dmg` and AppImage (M6-T5). That task proposes its tool or crate.

**Test layers.** Test names start with the requirement they verify, for example `unt_10_mixed_lengths_multiply`.

1. **Core** (`cargo test`): editing, parser, units, evaluator, files, golden documents. Most tests live here.
2. **Layout:** position map round trips (caret to rectangle to click gives the same caret), line breaks equal on canvas and page, text extracted from the PDF.
3. **App:** kept thin. Its tests run the whole window code without a screen, with made-up key and mouse events. The release checklist covers the rest on each OS.

**Continuous integration (CI).** Every push runs clippy with warnings as errors and all tests on Linux, Windows and macOS. Format, `cargo deny` and `cargo audit` run on Linux only, because their results do not depend on the OS. Advisories that cannot be fixed yet are ignored by ID in `.cargo/audit.toml`, each with a reason and a "revisit if" condition. The ≥ 90% core line coverage gate also runs on Linux only.

**Release artifacts** (PLT-03, no installer or admin rights).

| OS | Artifact |
| --- | --- |
| Windows 10 and 11 | `radium-math.exe`, portable |
| macOS | `Radium Math.app` in a `.dmg` |
| Linux | `Radium-Math-x86_64.AppImage` |

Builds are unsigned for now, so macOS and Windows show a warning on first launch.

# Part C: Milestones

## 19. Rules for every session

This file is the only planning document. It replaces the separate requirements, architecture and milestone documents.

1. Read `CLAUDE.md`, then the task and the sections it names.
2. Work on one milestone at a time, and only on tasks listed under it.
3. Before starting a task, propose how you will do it and wait for approval.
4. When a task is done (code, tests and docs, all passing CI), tick its box in the same commit.
5. Ideas outside the current milestone go in the Backlog (Section 22), not into the code.
6. A milestone is finished only when its exit criteria are met and a fresh-session review finds no open gaps.

## 20. Milestone overview

M3 is the first version you can use. M2 is the same whichever way M1 turns out.

| Milestone | Goal | Exit criteria |
| --- | --- | --- |
| M0 Restart | Clean repo, Rust toolchain, CI | An empty window opens; CI passes on all three OSes |
| M1 Editor spike | Throwaway editor prototype | It passes, or the fallback is chosen |
| M2 Calculation | Math and units, no UI | 10 worked problems, approved by the user, give the right answers |
| M3 Editor and files | The real editor, with live math and saving | Write, save and reopen a document; recover one after a forced crash |
| M4 Engineering completeness | All units, functions, integrals, show-work, checks | One of your past analyses is rewritten in Radium Notebook |
| M5 Report quality | Images, themes, page layout, PDF export | That analysis exports to a PDF fit to hand to a checker |
| M6 Release | Hardening, performance, portable builds | Release checklist passes on Windows, macOS, Fedora (Wayland) and Ubuntu (X11) |

## 21. Tasks

### M0 Restart

- [x] M0-T1 Clear the old code from `main` (kept at tag `archive/typescript`). Remove `docs/adr/`, whose surviving decisions are in Section 2 (MNT-06 decisions recorded here). Rewrite `CLAUDE.md` and `README.md` for Rust.
- [x] M0-T2 Cargo workspace with the three crates, shared lints, `unsafe` forbidden, the disallowed `std` modules from Section 11, and an empty egui window (MNT-01 no `unsafe`; MNT-02 inward-only layers; MNT-03 Typst and egui each in one crate).
- [x] M0-T3 CI on Linux, Windows and macOS: format, clippy, tests, `cargo deny`, `cargo audit`. The coverage gate moved to M2-T1 (MNT-05 lint enforced; SEC-03 calculation isolated; SEC-15 dependency audits).

### M1 Editor spike

Throwaway code, kept on the branch `spike/editor` and never merged into `main`; the commands and tests named below run there. It answers one question: is WYSIWYG editing on Typst layout good enough to build on?

- [x] M1-T1 First confirm that our own span numbers survive Typst layout (Section 13.1). Then lay out one paragraph built as Rust content, draw it in egui, and place the caret from glyph spans, including line wraps, bold runs, trailing spaces and an empty paragraph.
- [x] M1-T2 Typing, click to place, drag to select, arrow keys, and accented and Asian text through an input method editor (IME).
  - **Not tested:** a real input method. Tests send simulated IME events only. List this as a known gap in the M1-T5 decision. Revisit if a user needs accented or Asian input.
- [x] M1-T3 One math block: enter `sigma := F/(A*2 in^2)` with a fraction, a power, a subscript and the unit slot, with the caret moving through every part.
  - **Result:** pass criterion 4 (entry feels natural) is met, judged by the user on 2026-12-25.
- [x] M1-T4 Measure a 50-page document of text and math: keystroke-to-screen time, full pagination time, scrolling, memory. Include one very long paragraph, since the edited block is laid out on the UI thread.
  - **To measure:** start a release build with `--measure`, or click "Run measurements" in the "50 pages" tab. Real input is ignored during the run.
  - **Results, 2026-12-25.** Times are per frame at 250% display scaling, as median / 95% within / slowest, in ms. They leave out the wait for the screen, estimated at 17 to 33 ms at 60 Hz. "Before" drew whole blocks; "after" draws only the visible strip of a block.

    | Measurement | Windows, before | WSL, before | WSL, after |
    | --- | --- | --- | --- |
    | Typing, normal paragraph (600 characters) | 5.6 / 7.8 / 10 | 15 / 28 / 29 | 13 / 27 / 31 |
    | Typing, math block | 3.5 / 5.6 / 6.5 | 18 / 28 / 34 | 10 / 27 / 35 |
    | Typing, very long paragraph (12,000 characters, about 3 pages) | 69 / 94 / 113 | 64 / 97 / 125 | 22 / 37 / 39 |
    | Scrolling | 8.5 / 10 / 120 | 12 / 18 / 228 | 9.4 / 15 / 30 |
    | Page layout after an edit, on its own thread | 22 / 56 / 109 | 41 / 109 / 123 | 39 / 111 / 136 |

    WSL figures are the worse of two runs.
  - **Also on Windows:** the first layout of all 53 pages took 144 ms, and memory was about 200 MB.
  - **Pass criterion 3 (line breaks agree) is met** for all 230 paragraphs, checked by a test.
  - **Pass criterion 2 (keystroke ≤ 50 ms)** is met for normal paragraphs and math. The very long paragraph failed on Windows before the strip fix, and has not been measured there since. M1-T5 records how this was settled.
- [x] M1-T5 Run it on Windows and Linux (Wayland), and macOS if a machine is available. Record the results and the go or fall-back decision in Sections 2 and 13.1 (MNT-06 decisions recorded). Choose the fonts.
  - **Decision, 2026-12-25: go,** with the gaps below accepted by the user. Fonts are in Section 18.

    | Criterion | Verdict | Basis |
    | --- | --- | --- |
    | 1 Caret and clicks | Met | Tests in M1-T1 to M1-T3 |
    | 2 Keystroke ≤ 50 ms | Accepted | Measured on Windows for normal paragraphs and math. Assumed for the very long paragraph |
    | 3 Line breaks agree | Met | Test over 230 paragraphs (M1-T4) |
    | 4 Math entry feels natural | Met | Judged by the user (M1-T3) |
    | 5 No blocking defect | Accepted | None recorded on Windows, or on Linux under X11 in WSL. Wayland is unverified |

  - **Very long paragraph:** the user chose not to repeat the Windows measurement after the strip fix. Scaling the old Windows figure by the improvement seen in WSL suggests 53 to 69 ms with the wait for the screen, slightly over the limit. This is an estimate, not a measurement. Revisit if typing in a long paragraph feels slow.
  - **Wayland:** no Linux machine was available. The test moved to the start of M3, because M2 has no window.
  - **macOS:** no run on a real machine is recorded. CI compiles and tests the code there.
  - **Input methods:** real ones are untested (M1-T2).
- **Milestone review, 2026-12-25: exit criterion met.** The "go" stands. The review found these further gaps:
  - **Chosen text font:** the spike's text used Typst's default font, Libertinus Serif. The review ran the layout and app tests with New Computer Modern Book in a scratch copy. Two failed, only because they assume Libertinus letter widths (page count and a wrap point), and passed once those numbers were adjusted. Layout speed was similar.
  - **Typing speed on Linux:** in WSL, 95% of keystrokes in a normal paragraph took up to 27 ms. With the estimated wait for the screen, that is 44 to 60 ms, so criterion 2 is unproven on Linux. It is measured in the Fedora test before M3.
  - **Empty math boxes:** a click near the right edge of an empty box, in the last 10 to 30% of its width, puts the caret outside it. M3-T4 fixes this.
  - **Wide equations:** an equation 1,135 pt wide ran off both sides of a 480 pt page (Q16).
  - **macOS CI:** the tests passed on `spike/editor`. On `main` the macOS job has not run since the restart, because GitHub had no free Mac runner.

**Pass criteria.** All five must hold.

| # | Criterion | If it fails and a short fix does not solve it |
| --- | --- | --- |
| 1 | The caret and clicks land correctly in every T1 to T3 case | Block editor fallback; revise M3 |
| 2 | A keystroke reaches the screen in ≤ 50 ms in the 50-page document, in a release build (PRF-03 typing latency) | Block editor fallback; revise M3 |
| 3 | Line breaks on the canvas equal those in the paged layout (EXP-02 PDF matches screen) | Stop and decide: EXP-02 is a Should, and the fallback does not fix this |
| 4 | Entering the T3 expression feels natural to you | Block editor fallback; revise M3 |
| 5 | No blocking defect on Windows or Linux | Stop and revisit D1 (egui), which the fallback also uses |

### M2 Calculation (no UI)

- [x] M2-T1 Exact fractions and dimensions with checked arithmetic, and property tests. Add the ≥ 90% core line coverage gate to CI with cargo-llvm-cov (UNT-08 exact factors; MNT-04 core coverage and property tests for units).
- [x] M2-T2 Unit registry: SI with prefixes, main US customary units, exact factors (UNT-05 unit library; UNT-08).
- [x] M2-T3 Math tree, text syntax and parser, with round-trip tests and limits (MTH-01 natural-notation entry; SEC-05 size and depth limits).
- [x] M2-T4 Evaluator on quantities: arithmetic, comparisons, standard functions, constants, angles (UNT-01 numbers carry units; UNT-02 dimension checking; UNT-07 angles; UNT-10 automatic conversion; MTH-13 built-in functions; SEC-02 only our evaluator).
- [x] M2-T5 Offset temperatures (UNT-06 absolute versus difference).
- [x] M2-T6 Scope and top-to-bottom walk; errors and blocked regions (MTH-02 definitions bind below; MTH-04 strict order; MTH-05 redefinition shadows; MTH-12 errors shown, never stale values; REL-02 failures contained).
- [x] M2-T7 Change detection, time limit and cancellation (MTH-06 automatic recompute; MTH-07 incremental; SEC-04 time limit).
- [x] M2-T8 Display units, unit system defaults and number formats (UNT-03 display unit; UNT-04 SI or US default; MTH-11 number format; ACC-01 full precision kept).
- [x] M2-T9 Golden test runner and the first 10 worked problems, needing nothing from M4 (ACC-02 verification suite; MNT-07 golden files). They include a thermal expansion and a torque, to exercise the rules for °C and for shared dimensions (Section 15).
  - **Runner:** `crates/core/tests/golden.rs`; the file format is in `tests/golden/README.md`.
  - **Problems:** Claude wrote them, and the user approved their use for now on 2026-12-25. Expected values come from a separate 40-digit calculation, and all agree to 1e-12.
  - **Limit:** the formulas and inputs of both calculations have the same author, so a wrong formula would not be noticed. Material and fluid properties are typical values that were not looked up.
  - **Speed:** a 200-region document takes 3.6 ms to calculate in full, in a release build in WSL (PRF-02 full recalculation ≤ 500 ms). It has no integrals, which come in M4.

### M3 Editor and files

Written for the WYSIWYG editor. M1 chose it on 2026-12-25.

**Test Wayland on Fedora** (moved from M1-T5; PLT-01 supported platforms). The user put this off on 2026-12-25 and set no new date. M6-T6 (release checklist) is the latest, because it covers Fedora. Until then, M3 rests on X11 under WSL and on earlier Windows runs.

- **Known issue:** in WSL (Windows Subsystem for Linux), the empty M0-T2 window exits at startup under Wayland. On 2026-12-24 it failed in 5 of 5 timed runs with `Io error: Broken pipe (os error 32)` and `WinitEventLoop(ExitFailure(1))`; X11 worked in 5 of 5. Forcing Vulkan (`WGPU_BACKEND=vulkan`) did not reliably fix it. The cause is unknown.
- **Test:** in a Wayland session, run `env -u DISPLAY cargo run -p radium-app` five times. Unsetting `DISPLAY` rules out X11. If the window stays open every time, treat the issue as specific to WSL. If it fails, rerun with `WAYLAND_DEBUG=1` (logs every display message), save the output, and revisit D1 (egui).
- **Typing speed:** on the same machine, run `cargo run --release -p radium-app -- --measure` on `spike/editor`, and record the results beside those in M1-T4 (PRF-03 typing latency ≤ 50 ms). WSL may not represent a real Linux desktop.

- [x] M3-T1 Document model, `edit::apply`, selection and undo (EDT-02 insert, delete, reorder; EDT-03 undo across all blocks; FIL-04 stable block IDs; PLT-02 tested without a window).
- [x] M3-T2 Text editing: headings, marks, lists, links (TXT-01 headings and marks; TXT-02 nestable lists).
- [x] M3-T3 Block layout, position map, canvas and the closed Typst environment (`world.rs`) with the fonts from Section 18, from the spike's findings (PRF-03 typing latency; SEC-01 text never reaches Typst as code; SEC-07 no network; REL-02 layout failures contained). Includes breaking wide equations (Section 13.5).
- [x] M3-T4 Math editing: tree navigation, templates, unit slot with autocomplete (MTH-01 natural-notation entry; UNT-01 numbers carry units). A click anywhere in an empty box must put the caret inside it (M1 review).
- [x] M3-T5 Calculation thread; results and errors drawn beside regions (MTH-03 result beside expression; MTH-06 automatic recompute; MTH-12 errors shown; PRF-04 UI never blocked). Set the thread's stack size explicitly, for example 8 MB: the deepest allowed expression needs up to 1.75 MB in a debug build, close to the 2 MB default (M2 review).
- [x] M3-T6 Typed Markdown shortcuts; copy and paste of text, Markdown and blocks (TXT-05 Markdown as you type; EDT-04 copy and paste; SEC-12 paste reduced to the model).
- [x] M3-T7 File format: write, read, limits, migrations (FIL-01 to FIL-05 file format; SEC-10 validate before use; SEC-11 zip limits).
- [x] M3-T8 New, open, save, save-as, close; atomic saves (EDT-01 open and save; REL-01 atomic saves; SEC-09 only user-chosen files).
- [x] M3-T9 Autosave and recovery (EDT-05).
- [x] M3-T10 Menus, toolbar and keyboard access (EDT-06 everything reachable by keyboard).
- [x] M3-T11 `=` at the end of a definition shows its value; `:` types `:=` (MTH-01 natural-notation entry; MTH-03 result beside expression). Asked for by the user before the M3 review.
- [x] M3-T12 Display unit of a result, typed in the math block (UNT-03 display unit). Moved from M4-T2.

**Closed on 2026-12-30.** T1 to T12 are done, and the review found no gap that is still open.

- **Works in the window:** typing, math entry with live results, typed Markdown, copy and paste, marks, headings, lists, selection, undo, and moving blocks by key or by dragging a handle. Checked under X11 in WSL only.
- **Exit criterion:** met under X11 in WSL. A document was written, saved and opened again, and another was recovered after `kill -9`.
- **Typing speed** (PRF-03, ≤ 50 ms): 1 ms per keystroke at the median and 15 ms at most, in a 50-page document with 201 math blocks, in a release build in WSL. This covers the app's own work, from the key to the finished image, in a window of 960 × 600 pixels without a screen. It leaves out the graphics card and the wait for the screen, up to 17 ms at 60 Hz. Repeat it with `cargo test --release -p radium-app prf_03 -- --ignored --nocapture`.
- **Review on 2026-12-30:** it found five gaps, all fixed: "Don't save" followed by Open, three security advisories in zbus and zvariant, a panic while drawing a block, a paste too large to save, and blocks with only invisible characters. The other checks passed on Fedora.
- **After the fixes:** the user reported on 2026-12-30 that CI passed and that the app works on the Fedora desktop.
- **Moves on:** the Fedora Wayland test above has no recorded result for its five runs, so it stays open until M6-T6 at the latest.
- **Windows build in CI:** each push also builds `radium-app.exe`, kept for 14 days under "Artifacts" on the run's page. The user asked for this part of M6-T5 (portable builds) early, to try the app on Windows.

### M4 Engineering completeness

- [x] M4-T1 Full unit library and user-defined units (UNT-05 unit library; UNT-09 user units).
- [x] M4-T2 Number format per region in the UI (MTH-11 number format). The display unit moved to M3-T12.
- [x] M4-T3 User-defined functions (MTH-08).
- [x] M4-T4 Sums, definite integrals and root finding (MTH-16 numeric methods with units). Q13 (tolerance) is settled in Section 14.
- [x] M4-T5 Settle Q6 (Section 13.8), then implement show-work (MTH-10 formula, substituted values, result).
- [x] M4-T6 Check regions and summary panel; marking of redefined names (MTH-14 pass/fail with summary; MTH-05 redefinition marked).
- [x] M4-T7 Inline math and live values in text (TXT-03 inline math; TXT-04 live values).
- [x] M4-T8 `=` goes to the end of the entry, wherever the caret is (MTH-01 natural-notation entry). Asked for by the user before the M4 review.
- [x] M4-T9 Tab works in text (EDT-06 keyboard access). Section 13.2 has the rules. Reported by the user before the M4 review.
- [x] M4-T10 Application icon and displayed name (PLT-01 platforms). Asked for by the user after the M4 review.
  - **Name:** the app is shown as "Radium Notebook", and its Linux application ID and icon name are `radium-notebook`. The crates, the binary, the `.rmath` extension and the repository keep their names. So do the format name `radium-math` in saved files, because older documents would be refused otherwise, and the recovery folder, because existing copies would be lost.
  - **On Wayland** the desktop finds the icon through the `.desktop` file, whose name must match the application ID. The icon built into the app is used on X11, Windows and macOS.
  - **For development,** `assets/linux/install-dev.sh` installs the `.desktop` file and the icons for the current user.
  - **Checked by the user** on COSMIC under Wayland: the icon shows in the dock, the app launcher and the window switcher.
- [x] M4-T11 Negligible values in integrals and sums (MTH-16 numeric methods). Settles the open decision of the M4 review; Section 14 has the rule.

**Closing M4:**

- [x] **Speed,** measured on 2026-12-30 on Linux (16 processor threads) in release builds. A full recalculation of 200 regions, among them 40 integrals and 40 roots, takes 13 ms (PRF-02, ≤ 500 ms). A keystroke in the 50-page test document takes 0.4 ms at the median and 2.3 ms at most (PRF-03, ≤ 50 ms), measured as in M3.
- [x] **Exit criterion:** met on 2026-12-30 with the user's `examples/Contact Stress in a Maxwell Coupling.rmath`. It asked for one of the user's past analyses, rewritten in the app. It also tests the show-work convention (Section 13.8), and shows which units are missing.
- [x] **A look at the new features in a real window.** So far they have been tested without a screen, and show-work and math in text also as rendered pictures.
  - **Seen on 2026-12-30** in a window under X11 on Fedora, from parts of the tutorial: tabs, number formats, show-work, own units and functions, sums, integrals, roots, math in text, errors and a failed check. All were drawn correctly.
  - **Tried by the user** on 2026-12-30, who found no problems.
- [x] **CI** on all three systems. Passed on 2026-12-30 for `d9f0487`.
- [x] **Review** in a fresh session. Done on 2026-12-30.
  - **Fixed:** M3 files with U+FFFC in their text were refused; a wrong redefinition of a unit left the old one in use; show-work and live values repeated a value in a unit that had changed; show-work could take gigabytes of memory; roots of steep functions were refused as jumps; integrals of functions with few correct digits did not converge; constants had no live value; an unknown unit in a function was reported only at its calls.
  - **Decided afterwards:** ∫ exp(−x²) dx from 0 to 50 was an error, because the function is too small for an `f64` far from its peak. M4-T11 fixed it.
  - **Not covered:** the window was not opened. Its code was read, and its tests pass.

### M5 Report quality

**Plan, approved by the user on 2026-12-30.** Build order: T1, T2, T5, T7, T3, T4, T8, T6. Headers and numbers show only on real pages, so pages and the PDF come first. The user also approved the commits in advance, task by task.

- **Tried in a scratch copy** with Typst 0.15.1: 41 pages took 49 ms and their PDF 13 ms in a release build. All 2,081 lines broke as on the canvas, two exports were identical, and the PDF text could be extracted. Results, show-work and lists were not part of it.
- **Changed in M5-T5:** we make the pages ourselves from blocks that Typst has typeset (Section 13.4), and not with Typst's page layout as in this trial.
- **Pages and PDF** come from one layout, so the preview and the export cannot differ (EXP-02). "Page n of N" is added after layout, when N is known.
- **Equation numbers** (STY-04) are switched on or off for the whole document, and can be switched off for single math blocks. Section numbers are a setting of the document too. All are off by default.
- **The date** in headers is typed by the author. The same document then always gives the same PDF, and no date crate is needed.
- **Theme fonts:** the present one and New Computer Modern Sans, whose license allows it.
- **Before an export,** the app says how many errors, failed checks and excluded regions the document has.
- **`tests/golden/files/v3.rmath`** holds everything that file version 3 added, as for versions 1 and 2 (FIL-02).
- **Speed after all tasks,** in a release build with numbering on: the longest keystroke in about 44 pages takes 13 ms, and the pages follow after 7 ms (PRF-03, ≤ 50 ms).

- [x] M5-T1 Images: insert, paste, caption, resize, align (IMG-01 to IMG-04 images; SEC-06 SVG isolation; EDT-04 image paste).
  - **Speed:** in the caption of a photo of 12 million pixels, a keystroke takes 24 ms at most in a release build (PRF-03, ≤ 50 ms). Pasting that photo takes 0.3 s, during which the window waits.
  - **Accepted gaps:** files cannot be dropped on the window under Wayland, because winit 0.30.13 does not support it. Text in an SVG uses our fonts. Other programs get only the caption of a copied image.
  - **Tried** by the user in a real window on 2026-12-30, and found to work well.
- [x] M5-T2 Themes and page setup (STY-01 paper, orientation, margins; STY-02 document-wide styles).
  - **Themes:** Standard, Modern (sans) and Compact are starting points. Fonts, sizes, line spacing, colors and heading styles can then be changed for the document.
  - **On screen** the text is as wide as on the page, and a page wider than the window scrolls sideways. The other margins show once there are pages (M5-T5).
  - **Accepted gaps:** math has one font and black ink in every theme. A theme belongs to its document and cannot be saved for others.
- [x] M5-T3 Headers and footers (STY-03 header and footer fields).
  - **Header and footer** have a left, middle and right part. Each is typed text with fields such as `{title}` or `{page}`. They stand in the margins, and shrink if they are too long.
  - **The PDF** has the title and author in its properties too.
  - **The title block** (STY-06) was built and then taken out again, as the user decided on 2026-12-30. It is in the Backlog.
  - **Accepted gaps:** headers show in the preview and the PDF, but not on the canvas. All pages have the same header.
- [x] M5-T4 Numbering and cross-references (STY-04 equations and sections; IMG-02 figure numbers).
  - **Document → Numbering…** switches the numbers of equations, figures and sections. Only figures are numbered at first, and only with a caption. Sections can begin at heading 2, so that heading 1 is the title. "Number this equation" switches the number of single equations.
  - **References** (Insert → Reference…) show "Section 1.2", "Equation (3)" or "Figure 1" and follow their target. One whose target has no number, or is gone, is a red "?", and an export tells how many there are.
  - **Accepted gaps:** a clicked reference does not go to its target. Text with references cannot be pasted into another document as it is, only as words.
- [x] M5-T5 Page-break markers and paged preview (STY-07 continuous editing with page markers).
  - **Speed,** in a release build: in a document of about 40 pages, the pages follow 3 ms after a keystroke. The longest keystroke takes 10 ms with this running beside it (PRF-03, ≤ 50 ms).
  - **Preview:** Ctrl+P. It cannot be edited, but undo, theme and page setup work and are seen at once.
  - **Accepted gaps:** copied blocks lose their page breaks. The preview has no zoom of its own.
- [x] M5-T6 Collapse regions and exclude them from export (STY-05).
  - **Collapse:** a heading hides its section, up to the next heading that is not deeper (Ctrl+Alt+H, or the triangle beside it). This is only for the editor: preview and PDF show everything. The caret passes a collapsed section, and whatever else leads into it opens it. Moving or deleting the heading takes the section along.
  - **Leave out of the export** (Ctrl+Alt+L) works on any selected blocks, and on all of a collapsed section. They look faded, are still calculated, and get no number. The app tells how many there are before an export.
  - **Accepted gaps:** a pasted copy of blocks is neither collapsed nor left out. Opening a section is a step to undo.
- [x] M5-T7 PDF export (EXP-01 vector, searchable PDF; EXP-02 matches screen layout).
  - **Checked** with `pdftotext` and `pdffonts` on both examples: the text can be extracted, and every font is embedded. Links in the text can be clicked.
  - **Speed:** a document with a photo of 12 million pixels takes 0.4 s in a release build, during which the window waits.
  - **Accepted gaps:** the PDF has no bookmarks for headings, and no tags for screen readers, because Typst makes both only in its own page layout. A block that cannot be typeset is not counted among the problems, but has a message in its place.
- [x] M5-T8 A comment field for equations (STY-08 equation comments). Asked for by the user on 2026-12-30.
  - **Built and then taken out again,** as the user decided on 2026-12-30. It is in the Backlog.

**To close M5:**

- [x] **Exit criterion:** the user judges the exported Maxwell analysis fit to hand to a checker. Accepted by the user on 2026-12-31.
- [x] CI passes on all three systems. It did for commit `e8469a6`.
- [ ] **Review** in a fresh session.
- [x] The user tries what no test covers in a real window: the dialogs, the preview, and the marks of collapsed and excluded blocks. Accepted by the user on 2026-12-31.

### M6 Release

- [ ] M6-T1 Fuzzing and malicious-file corpus (SEC-14 fuzzing of file parser, math parser and evaluator).
- [ ] M6-T2 Fix the reference machine (Q9), then benchmark and tune (PRF-01 start ≤ 2 s; PRF-02 recalculation ≤ 500 ms; PRF-03 typing latency ≤ 50 ms).
- [ ] M6-T3 Security review against SEC-01 to SEC-15 (all security requirements).
- [ ] M6-T4 Verification suite to 20 problems (ACC-02).
- [ ] M6-T5 Settle Q10 (macOS versions); portable builds in CI (PLT-01 platforms; PLT-03 no installer or admin rights).
  - **Icons** (from M4-T10): put `assets/icon/windows/radium-notebook.ico` into the `.exe` as a resource. This probably needs a build crate, such as `winresource`; check its license and ask first. Put `assets/icon/macos/radium-notebook.icns` into the `.app`, named in its `Info.plist`. The AppImage uses `assets/linux/radium-notebook.desktop`.
  - **Names:** decide whether the files in Section 18 and the CI artifact `radium-math-windows` take the name Radium Notebook.
- [ ] M6-T6 Release checklist on every OS, then tag v1.0.0.

## 22. Backlog

Ideas outside the current milestone. Triage at each milestone boundary.

- Command-line tool to check a document or export its PDF.
- Screen-reader support for the document area.
- Title block on the first page (STY-06): a table with title, document number, revision, author, checker and date. To be put in a later milestone. A working version is in commit `3060fc1`, and the dialog and the file already have its fields.
- Comments on equations (STY-08): one line, such as a reference or a remark, below the equation and its number. To be put in a later milestone. A working version is in commit `0facb73`. Files of version 3 may hold a `comment`, which is ignored for now.

## 23. Change log

- 2026-12-24: Restarted in native Rust. Dropped multi-user editing, mobile, symbolic math, vectors and matrices, and HTML export from v1. Merged the requirements, architecture and plan into this file. The TypeScript version and its documents are at tag `archive/typescript`; task IDs in commits before that tag refer to the old plan.
- 2026-12-24: Reorganized this file into requirements, architecture and milestones, and added a roadmap. Decisions D1 to D14 and all task IDs are unchanged. Corrected SEC-03 enforcement, the SVG control, the span risk, dimension overflow and the performance test method. Linked SEC-01, SEC-07 and REL-02 to M3-T3. Added Q11 to Q15.
- 2026-12-25: M1 chose the WYSIWYG editor (D3), with gaps accepted by the user and listed under M1-T5. Updated the "revisit if" conditions of D1, D3 and D4; their choices are unchanged. Chose New Computer Modern in Book weight for text and math. Moved the Fedora Wayland test to the start of M3.
- 2026-12-25: Reviewed M1 and closed it. Added Q16 (equations wider than the text), a typing speed measurement to the Fedora test, and the empty-box click fix to M3-T4. No decision changed.
- 2026-12-25: Planned M2. Settled Q11 (neutral display defaults), Q12 (°C in products is an error, with `kelvin(T)` to convert), Q15 (only written numbers as exponents on units) and the 5 s time limit in Q9. The reasons are in Sections 14 and 15. Left out num-bigint: 128-bit integers hold every planned unit factor. Test-only crates are no longer checked against the core allow-list.
- 2026-12-25: Changed the M2 exit criterion from 10 of the user's past problems to 10 worked problems written by Claude and approved by the user for now. The first check against real work is now M4, which rewrites a past analysis. Revisit if a past problem with a known answer is at hand sooner.
- 2026-12-25: Reviewed M2. Fixed four defects: results too small for an `f64` shown as zero, an old value left in use after some failed redefinitions, mixed temperature kinds in `min` and `max`, and long expressions that could not be read back. Added a tolerance to floor and ceil, and recorded cos(90°) as an accepted gap (both in Section 15). Added a stack size to M3-T5. M2 closes once CI passes.
- 2026-12-25: Started M3. The user settled Q14 (allow `zenity`, which changes SEC-09), Q16 (break wide equations at operators) and the 30 s autosave interval in Q9, and put off the Fedora Wayland test. The reasons are in Sections 13.5 and 17.
- 2026-12-25: Stopped M3 after T3. Its section records what works, what is untested, and the planned approach for T4 to T10.
- 2026-12-26: Continued M3. The file format uses our own zip code instead of the `zip` crate, because of security advisories (Section 17). D8 (one zip file) is unchanged.
- 2026-12-26: The user added two tasks to M3 before its review. M3-T11 changes D12 (math syntax): a definition can end with `=` to show its value, so that no second math block is needed. M3-T12 takes the display unit (UNT-03) from M4-T2.
- 2026-12-30: Reviewed M3 and closed it. Fixed the five gaps listed in its section. No decision changed. The Fedora Wayland test stays open.
- 2026-12-30: The user approved the plan for M4 and its commits in advance, task by task. M4-T1 defines units in the document as `1 ply := 0.005 in`, and adds the built-in units t, oz, lbmol, Torr, mmHg, inHg, eV to GeV, ha, acre, gpm and cfm.
- 2026-12-30: File format version 2 covers all of M4, because it only adds optional fields. The rule in Section 17 now asks for a migration function only when older files change their meaning. Approved with the plan for M4.
- 2026-12-30: Settled Q13 (convergence tolerance): 1e-12, with roots measured against the root itself (Section 14).
- 2026-12-30: Settled Q6 (show-work convention): every name is replaced once, with units (Section 13.8).
- 2026-12-30: The user added M4-T8 to M4 before its review: `=` typed in a math block goes to the end of the entry (Section 13.6).
- 2026-12-30: The user added M4-T9 to M4 before its review: Tab does nothing in paragraphs and headings.
- 2026-12-30: Finished M4-T9. Text can now hold tabs, so file format version 2 allows them too. The tab width and Shift+Tab were settled during the work, after the user asked to proceed with the rest of M4 (Section 13.2).
- 2026-12-30: Reviewed M4 and fixed the gaps listed in its section. An integral of a function that is itself inexact may now have an estimated error of up to 1e-9 instead of 1e-12 (Section 14). No decision in Section 2 changed. M4 stays open.
- 2026-12-30: The user added M4-T10 to M4 after its review: an application icon, and "Radium Notebook" as the displayed name. Embedding the icon in the Windows and macOS files is left to M6-T5. No decision in Section 2 changed.
- 2026-12-30: The user added M4-T11 to M4, which settles the last open decision of its review: values too small for an `f64` count as zero in integrals and sums if they provably do not matter (Section 14). The user's Maxwell coupling analysis meets the exit criterion of M4. No decision in Section 2 changed.
- 2026-12-30: Closed M4. All its exit conditions are met, and CI passes on all three systems. No decision in Section 2 changed.
- 2026-12-30: Planned M5 and approved its commits in advance. Images in a file are named after their block instead of a hash, which drops `sha2` and the 8 crates it brings into core. `image` replaces `arboard` on the approved list, because egui already delivers pasted images. Added M5-T8 and STY-08 (equation comments), asked for by the user. No decision in Section 2 changed.
- 2026-12-30: M5-T5 puts typeset blocks on pages with our own code instead of Typst's page layout (Section 13.4). D10 is unchanged: Typst still typesets everything. A page break is a mark on a block and not a block of its own.
- 2026-12-30: The user took the title block (STY-06) out of M5 and put it in the Backlog, for a later milestone. Headers and footers (STY-03) stay.
- 2026-12-30: The user took equation comments (STY-08) out of M5 and put them in the Backlog, for a later milestone. No decision in Section 2 changed.
