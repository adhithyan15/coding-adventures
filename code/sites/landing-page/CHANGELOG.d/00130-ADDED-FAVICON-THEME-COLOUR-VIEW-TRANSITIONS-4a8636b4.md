### Added (favicon, theme colour, view transitions)

- Inline SVG "CA" favicon as a `data:` URI, light and dark `theme-color` meta tags (replacing the single dark value), and `@view-transition { navigation: auto; }` when reduced motion is not requested.
- `minifyCss` drops the leading zero of bare decimals (`0.75rem` becomes `.75rem`, never inside strings or names), which pays for the new header markup inside the 43,000-byte first-paint budget.
