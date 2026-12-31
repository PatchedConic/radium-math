# Radium Notebook

A desktop app for writing engineering calculation documents: formatted text, captioned images, and live natural-notation math with units, evaluated top to bottom and exported to PDF.

Status: being rewritten as a native Rust app. You can write, calculate with units, save and reopen documents (milestones M2 and M3). The engineering features of M4, such as functions, integrals, checks and show-work, are in place and under review. Page layout and PDF export (M5) and a release (M6) are still to come.

The earlier TypeScript version is kept at the git tag `archive/typescript`.

## Build from source

Install Rust through [rustup](https://rustup.rs), then run:

```sh
cargo run -p radium-app
```

Setup notes for Ubuntu and WSL are in [CLAUDE.md](CLAUDE.md#commands).

## License

[MIT](LICENSE)
