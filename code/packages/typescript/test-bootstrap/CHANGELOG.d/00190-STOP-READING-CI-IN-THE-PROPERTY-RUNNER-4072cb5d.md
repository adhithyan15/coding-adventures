### Stop reading CI in the property runner

- **Behaviour change:** `checkProperty` and `assertProperty` no longer read `process.env.CI`. `isCi` defaults to false, so a CI caller must pass `isCi: true` to keep counterexamples out of public logs. `executeWarrantModule` takes the same option.
- The host-free scan now finds `process` and `console` however they are reached.
