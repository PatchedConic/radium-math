# Radium Math

A desktop app for writing engineering calculation documents: formatted text, captioned images, and live natural-notation math with units, evaluated top to bottom and exported to PDF.

Status: restarting as a native Rust app (milestone M0). The app only opens an empty window so far. The roadmap, requirements, architecture and tasks are in the [project plan](docs/plan.md).

The earlier TypeScript version is kept at the git tag `archive/typescript`.

## Build from source

Install Rust through [rustup](https://rustup.rs), then run:

```sh
cargo run -p radium-app
```

Setup notes for Ubuntu and WSL are in [CLAUDE.md](CLAUDE.md#commands).

## License

[MIT](LICENSE)
