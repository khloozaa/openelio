# Contributing

Thanks for helping. Please keep changes small and tested.

## Setup
```bash
cargo test            # all unit tests must pass
cargo run --release   # the GUI
```

## Rules
- Generated OpenFOAM dictionaries must be covered by a unit test (see `src/external.rs`).
- A new physics feature needs a validation case in `docs/validation.md`, with the reference source.
- Do not copy code from OpenFOAM (GPL). This project only starts OpenFOAM programs as separate processes.
- Run `cargo fmt` before committing.

## Reporting bugs
Use the bug template and paste the end of the Log panel.
