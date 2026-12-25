# Changelog

## 2026-12-25 (Security: jsdom no longer runs markup scripts in tests)

- vitest defaults jsdom to `runScripts: "dangerously"`, which runs `on*`
  handlers and created `<script>` elements found in the test page. jsdom is not
  a sandbox. The vitest config now sets `"outside-only"`. Test-only; no
  dependency or lockfile change.

## Unreleased

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.
- **Security:** `jsdom` `^31.1.0` (was `^25.0.0`) so the test tree resolves
  `parse5` 8.1.1 or later, clearing GHSA-wp8c-jm64-5g84 (high: denial of
  service). Test dependency only. jsdom 31 needs Node `^22.22.2`,
  `^24.15.0` or `>=26`; CI uses 22.23.5.

## 0.1.0 — Complete ENIAC Visualizer

### Added

- **Tab 1: The Triode Switch** — vacuum tube triode as a digital on/off switch
  - SVG triode diagram with cathode, grid, plate
  - Grid voltage slider (-15V to +5V)
  - Live plate current readout and conducting/cutoff state
  - Comparison callout: triode vs MOSFET
- **Tab 2: Decade Ring Counter** — 10 vacuum tubes = one decimal digit
  - 10 TubeIndicator components in a row, one glowing amber when "on"
  - +1 Pulse button, Set Digit dropdown, Auto Pulse mode
  - Carry detection on 9→0 wraparound with visual flash
- **Tab 3: ENIAC Accumulator** — multi-digit decimal addition
  - 4 decades (ones, tens, hundreds, thousands) with 40 tubes total
  - Number input + Add button with carry propagation
  - Per-digit trace table showing pulses, before/after, carry, step sequence
  - Overflow detection
- **Tab 4: ENIAC vs Binary** — side-by-side comparison
  - Left panel: ENIAC decimal with ring counter carry chain
  - Right panel: modern binary with 14-bit ripple-carry adder
  - Comparison table: representation, method, tube count
  - Adjustable operands
- Full i18n (58 strings), dark theme CSS, responsive layout
- 32 tests across all 4 tabs
