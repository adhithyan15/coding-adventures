# Changelog

## Unreleased

### Security

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.

### Changed

- Migrated tests from Vitest (`vitest`, `@vitest/coverage-v8`, jsdom, Testing Library, `vitest.config.ts`)
  to `@coding-adventures/test-bootstrap` and Node's native test runner
  (`--experimental-transform-types`, `--test-coverage-lines=80`, coverage scoped to `src/lib/**`). The two
  pure-logic test files moved to `tests/` so `tsc -b` and the Pages deploy build never type-check them.
  Tests 20 -> 23; `src/lib` 99.5% lines.
- `createParticleSystem(config, random)` now takes a `RandomSource` (`() => number` in [0, 1)) instead of
  calling `Math.random` itself. `useParticleSystem` (the React boundary) passes `Math.random`; tests pass a
  seeded or constant source, so the particle tests are deterministic. Three tests cover the injected source.
- Kept: Vite and `@vitejs/plugin-react` for dev server and bundling. `BUILD` runs `npm test`; added
  `BUILD_windows`.

## v0.1.0 — Initial Release

### Features

- **Vacuum Tube era**: Interactive triode cross-section with Child-Langmuir simulation, grid voltage slider, particle system for electron flow, plate current readout
- **BJT era**: NPN transistor cross-section with N-P-N layer visualization, depletion regions, base-emitter voltage slider, region/current/beta readouts
- **MOSFET era**: NMOS transistor cross-section with P-type substrate, N-type wells, SiO2 oxide layer, gate metal, dopant atoms, inversion channel formation, gate voltage slider
- **CMOS era**: Complementary inverter diagram with PMOS/NMOS pair, digital toggle, voltage transfer characteristic chart, Moore's Law scaling timeline
- **Particle system**: Pure TypeScript engine with Brownian jitter, fade-in/out, configurable spawn rate, respects prefers-reduced-motion
- **Accessibility**: All SVGs have dynamic aria-labels, readouts use aria-live="polite", full keyboard navigation via TabList, focus indicators, reduced motion support
- **i18n**: All visible text externalized to en.json, ready for additional languages
- **Shared components**: EraHeader, EducationalNarrative (collapsible), ParticleLayer, VoltageReadout
- **Responsive design**: Two-column layout collapses to single column on mobile
- **Tests**: Unit tests for particle system engine and vacuum tube model
