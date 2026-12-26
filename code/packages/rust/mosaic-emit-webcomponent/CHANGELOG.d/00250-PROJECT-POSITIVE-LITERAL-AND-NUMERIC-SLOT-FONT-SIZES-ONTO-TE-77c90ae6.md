- Project positive literal and numeric slot font sizes onto text and input/button
  controls, including semantic text cells. Restore authored fallback on invalid
  runtime values and avoid loop-local shadowing (#15692).

### Added -- `HostNavigationSplit` semantic web lowering (UI29-6, #15666)

`HostNavigationSplit` now emits a named `<nav>` pane and `<section>` detail in
a flex wrapper. The preferred pane width becomes its flex basis; UI48 retains
ownership of future runtime collapse.

### Added -- `HostButton` `selected` lowers to `aria-pressed` (UI86, #15420)

`selected : …` emits `aria-pressed`:

| authored | emitted |
| --- | --- |
| `true` / `false` | `aria-pressed="true"` / `"false"` |
| slot, loop binding or expression | `aria-pressed="${(…) ? 'true' : 'false'}"` |

