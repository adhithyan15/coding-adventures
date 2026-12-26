## 2026-10-08 (HostDraggable owns its native styled surface)

- Styled `HostDraggable` nodes now use a native `Rectangle` surface and lower
  authored fill, padding, gap, uniform and per-edge borders, radius, and
  supported pointer cursors without changing drag, keyboard, accessibility,
  payload, or `MultiEffect` source wiring (#17128).
- Explicit `border-*-style: none` suppresses that edge override, while
  unsupported styles and raw CSS shadows remain visible as degradations.

