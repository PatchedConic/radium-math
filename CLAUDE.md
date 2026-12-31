# Radium Notebook

Desktop app for engineering calculation documents: formatted text, images, and live math with units, evaluated top to bottom, exported to PDF. Native Rust: egui window, Typst typesetting, and our own editor, evaluator and units layer.

[docs/plan.md](docs/plan.md) is the only planning document. "Section n" below means a section of that file, and IDs such as `SEC-03`, `D5`, `Q9` or `M1-T4` refer to it. Read it after this file, starting with "Rules for every session" (Section 19).

Goal G4 governs everything: one hobbyist developer must be able to understand, test and change any part. Prefer the plain, explicit solution.

The earlier TypeScript version is at tag `archive/typescript`. Commits before the restart use task IDs from the old plan.

## Working agreement

- Work only on tasks in the current milestone. Propose how you will do a task and wait for approval before starting it. Ideas outside the milestone go in the Backlog (Section 22).
- Work one task at a time. Show what changed, then **wait for an explicit OK before each commit**.
- Edit the main checkout directly. Don't use git worktrees, even in background sessions (`.claude/settings.json` turns off the background-session worktree guard). Check `git status` before editing, and stop and ask if there are changes you didn't make.
- **Ask before adding any crate** not listed in Section 18. Every dependency must be MIT-compatible (no GPL, LGPL or AGPL).
- Choose crate versions published at least one day ago, so that a compromised release has time to be caught. Nothing enforces this automatically; check the date on crates.io.
- Never push without asking.
- A baseline decision (Section 2) changes only with the user's approval, by updating its row and adding a line to the change log (MNT-06).

## Commands

Run from the repository root.

| Command | What it does | Works from |
| --- | --- | --- |
| `cargo run -p radium-app` | Run the app | M0-T2 |
| `assets/linux/install-dev.sh` | On Linux, add the app and its icon to the launcher for the current user. It starts `target/debug/radium-app`, or the binary given as an argument | M4-T10 |
| `cargo test --workspace` | All tests | M0-T2 |
| `cargo test -p radium-core units` | Core tests whose path contains `units` | M0-T2 |
| `cargo fmt --all --check` | Formatting check (without `--check`, rewrites files) | M0-T2 |
| `cargo clippy --workspace --all-targets -- -D warnings` | Lint, warnings as errors | M0-T2 |
| `cargo deny check licenses bans sources` | License allow-list, banned crates, crates.io-only sources | M0-T2 |
| `cargo llvm-cov -p radium-core --fail-under-lines 90` | Core line coverage gate (MNT-04) | M2-T1 |
| `cargo deny --manifest-path crates/core/Cargo.toml check bans` | Refuses any crate in core that is not on its allow-list | M0-T2 |
| `cargo audit` | Security advisories | M0-T3 |

**CI** (`.github/workflows/ci.yml`) runs these on every push: clippy and tests on Linux, Windows and macOS, and the rest on Linux only.

Local setup:

- Install rustup; it then installs the Rust version pinned in `rust-toolchain.toml`. Update that pin deliberately, and check the list in `clippy.toml` against the new version.
- `cargo install cargo-deny --version 0.22.3 --locked`
- `cargo install cargo-audit --version 0.23.0 --locked`
- `rustup component add llvm-tools`, then `cargo install cargo-llvm-cov --version 0.9.4 --locked`
- Running the app under X11 on Ubuntu needs `sudo apt install libxkbcommon-x11-0`. The user runs any `sudo` command; never run it yourself.
- In WSL (Windows Subsystem for Linux), run the app under X11: `env -u WAYLAND_DISPLAY cargo run -p radium-app`. WSL's Wayland display dropped the connection in most test runs (see the start of M3 in the plan).

## Layers (Section 11, MNT-02)

Three crates, with dependencies one way only: `app → layout → core`.

| Crate | Folder | Owns | Must not use |
| --- | --- | --- | --- |
| `radium-core` | `crates/core` | Document model, editing, undo, math parser, units, evaluator, number formatting, file format | egui, Typst, files, network |
| `radium-layout` | `crates/layout` | Document to Typst content, block images, position map, paged layout, PDF, bundled fonts | egui, files, network |
| `radium-app` | `crates/app` | Window, canvas, input, panels, dialogs, clipboard, file reads and writes, threads | Typst directly |

Three checks enforce this:

- **Compiler:** a crate can use only what its `Cargo.toml` lists. Rust warns about unused dependencies, so add the links between our crates when they are first needed.
- **`cargo deny`:** `crates/core/deny.toml` lists the only crates core may use, apart from test-only crates. The root `deny.toml` allows egui only in `radium-app` and Typst only in `radium-layout`, and bans common network crates.
- **clippy:** `clippy.toml` lists the items of `std::fs`, `std::net` and `std::process` that `core` and `layout` must not use. `radium-app` opts out at the top of `main.rs`.

If a feature seems to need a forbidden import, the design is wrong. Move the code to the right crate, or pass the data in as an argument. Never weaken a rule to make an import pass without the user's approval.

## Security rules (Sections 5 and 16)

Documents are data, never code.

- **Document text never reaches Typst as source (SEC-01).** Build Typst content as Rust values with text as literal strings. Never format document text into Typst markup or parse it as Typst.
- **Only our evaluator computes math (SEC-02),** from a parsed tree. Unknown functions are errors.
- **Calculation has no file, network or UI access (SEC-03).**
- **Every evaluation is bounded:** a time limit checked in every loop and call (SEC-04), and size, nesting and call-depth limits (SEC-05). The depth limits matter most, because `catch_unwind` cannot catch a stack overflow.
- **Untrusted bytes enter at three points only:** file open, paste and image import. Each is validated before use (SEC-10, SEC-11, SEC-12), and nothing downstream trusts raw input.
- **Typst's environment (`world.rs`) serves only bundled fonts and the document's own images.** It refuses every other request, including relative paths from an SVG (SEC-06).
- **No network requests at all (SEC-07).**
- **Files and processes (SEC-09):** touch only files the user chose, plus the app's recovery and settings folder. Start no process except the default browser for a clicked link, after showing its address.

## Conventions

- **No `unsafe`** in this repo (MNT-01). Every lint exception carries a reason: `#[allow(clippy::name, reason = "…")]`.
- **Core purity:** core is pure functions over plain data. Edits go through `edit::apply(&State, Action) -> State`. Never store computed results in the document (FIL-03).
- **Errors:** return `Result`; don't use `unwrap` or `expect` on anything that depends on user input. A failing region reports a plain-language error. It never closes the app and never shows stale values (MTH-12, REL-02).
- **Release builds keep `panic = "unwind"`,** which `catch_unwind` needs (Section 14).
- **Matches** over our own enums list every variant instead of using `_`, so a new variant is a compile error until it is handled.
- **Tests:**
  - Start each test name with the requirement it verifies, for example `unt_10_mixed_lengths_multiply`.
  - Unit tests live beside the code. Golden documents go in `tests/golden/` (MNT-07, ACC-02), hostile files in `tests/malicious/`, and fuzz targets in `fuzz/`.
  - Use proptest property tests for the units layer (MNT-04).
- **Formatting:** rustfmt owns Rust code; don't hand-format it.
- **Documents:** in `docs/plan.md`, add a short description in parentheses after a requirement ID, except in the requirement tables. IDs are never reused.
- **Commits:** use Conventional Commit prefixes (`feat:`, `fix:`, `test:`, `chore:`, `ci:`, `docs:`). Keep one task per commit.

## Definition of done

A change is done when all of these hold:

1. Every command above that works at the current milestone passes, and CI passes once it exists.
2. New behavior has tests named by requirement. Core line coverage stays at ≥ 90% (MNT-04).
3. No new crate or layer-rule change went in without the user's approval.
4. Docs match the code: the plan, and this file's commands and rules.
5. The task's box in `docs/plan.md` is ticked in the same commit, and its "Next task" line is updated.
6. The user has reviewed the diff and said OK to commit.
