- `createParticleSystem(config, random)` now takes a `RandomSource` (`() => number` in [0, 1)) instead of
  calling `Math.random` itself. `useParticleSystem` (the React boundary) passes `Math.random`; tests pass a
  seeded or constant source, so the particle tests are deterministic. Three tests cover the injected source.
