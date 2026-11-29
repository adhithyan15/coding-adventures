# Changelog

## 0.1.0

- Bound each run slice with an independent remaining-instruction counter.
- Saturate cumulative cursor and report instruction totals at `u32::MAX` so
  diagnostic accounting cannot panic or wrap into extra execution fuel.
