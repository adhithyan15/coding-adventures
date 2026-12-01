# play-hamurabi

Interactive terminal CLI for **Hamurabi** (`GAME01`), wiring standard
terminal I/O (`stdin`/`stdout`) to the pure, deterministic `hamurabi`
simulation engine (`code/packages/rust/hamurabi`).

## How it fits in the stack

```text
stdin / CLI flags (--seed, --demo, --scripted, --help)
   ↓  play-hamurabi (bounded parser + interactive / scripted game loop)
hamurabi::step_year / validate_order / format_report
   ↓  rng (explicit PCG32 state inside HamurabiState)
Deterministic 10-year Sumerian resource simulation
```

- `code/packages/rust/hamurabi` holds zero ambient capabilities (`capabilities: []`)
  and performs no I/O.
- `code/programs/rust/play-hamurabi` is the thin, hardened host shell that parses
  command-line flags, bounds untrusted `stdin` lines, validates orders, and prints
  teletype reports.

## Usage

```sh
# Interactive 10-year reign (default seed 1968)
cargo run --

# Interactive reign with a custom PRNG seed
cargo run -- --seed 42

# Non-interactive 10-year steward demonstration
cargo run -- --demo
cargo run -- --demo --seed 2

# Non-interactive scripted mode reading orders from stdin
printf "0 2000 1000\n0 2000 1000\n" | cargo run -- --scripted

# Show command-line usage
cargo run -- --help
```

During interactive play, enter either one value per prompt (`acres_delta`,
`bushels_to_feed`, `acres_to_plant`) or all three space-separated values on the
first prompt, or type `quit` (`q`, `exit`) to abdicate early.

## Testing

```sh
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```
