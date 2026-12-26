## 2026-10-25 (Fixed container width floors)

- Preserve static non-shrinking Row/Column/Box widths on ordinary container
  surfaces, including painted wrappers. Reject state geometry and conflicting
  constraints; retain the unsupported flex-shrink diagnostic (#18250).

