- Raised `NOW_BUILDING_MAX_BYTES` from 44 to 45 KiB: design pass B added about
  0.7 KB of shared CSS (paper grid, serif headings, new tokens, forced-colors) to
  every page, which pushed the near-limit worst case 273 bytes over. The chrome
  allowance in the arithmetic is now 13 KiB; the blog ceiling stays at 48 KiB.
