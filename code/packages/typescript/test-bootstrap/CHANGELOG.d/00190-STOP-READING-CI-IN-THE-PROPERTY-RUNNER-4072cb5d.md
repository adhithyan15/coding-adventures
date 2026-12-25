### Stop reading CI in the property runner

- **Behaviour change:** `checkProperty` and `assertProperty` no longer read `process.env.CI`, and a failure now reports only a digest by default: no counterexample and no thrown text, which may quote it. `revealCounterexamples: true` (replacing `isCi`, with the opposite sense) opts in for local debugging. `executeWarrantModule` takes the same option.
- The host-free scan now finds `process` and `console` however they are reached.
