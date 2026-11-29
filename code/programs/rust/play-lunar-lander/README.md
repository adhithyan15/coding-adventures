# play-lunar-lander

Interactive terminal CLI and live `5x76` ASCII telemetry HUD for **Lunar
Lander** (`GAME02`), wiring terminal I/O (`stdin`/`stdout`) to the pure
fixed-point `lunar-lander` physics core and the `paint-vm-ascii` terminal
renderer.

## How it fits in the stack

```text
stdin / CLI flags (--seed, --demo, --auto-land, --scripted, --help)
   ↓  play-lunar-lander (bounded parser + guidance / interactive loop)
lunar-lander::step_burn / validate_burn / to_paint_scene
   ↓  paint-instructions::PaintScene (76x5)
paint-vm-ascii::render (scale_x=1, scale_y=1)
   ↓
Live 5x76 ASCII telemetry HUD on stdout
```

- `code/packages/rust/lunar-lander` performs pure 64/128-bit integer fixed-point
  kinematics with zero ambient authority (`capabilities: []`).
- `code/packages/rust/paint-vm-ascii` rasterizes the declarative `PaintScene`
  into the 5-row by 76-column ASCII instrument panel.
- `code/programs/rust/play-lunar-lander` drives both crates in a hardened
  interactive/scripted host shell.

## Usage

```sh
# Interactive Apollo LM descent
cargo run --

# Scripted autopilot demonstration achieving a Perfect touchdown (|V| <= 5 ft/s)
cargo run -- --demo
cargo run -- --auto-land --seed 1969

# Non-interactive scripted descent reading '<burn_rate> <duration>' from stdin
printf "0 10\n200 10\n" | cargo run -- --scripted

# Show command-line usage
cargo run -- --help
```

During interactive play, enter `<burn_rate> <duration>` on one line (for example
`150 10`, where burn rate is `0..=200` lb/s and duration is `1..=10` s), or
enter `<burn_rate>` alone and answer the duration prompt, or type `quit` (`q`,
`exit`) to abort the mission.

## Testing

```sh
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```
