- `index.html` — complete `<!DOCTYPE html>` document with
  `<script type="module" src="./{Component}.js"></script>` and
  `<mos-{kebab(Component)}></mos-{kebab(Component)}>` in `<body>`.
  The shell tag matches the `customElements.define` registration
  the emitter produces (same `to_kebab_case` helper + `mos-` prefix).
