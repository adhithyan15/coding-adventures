### Add six product pages to the products site (batch C)

- New `.product` records under `code/sites/products/data/` for `nib` (Live),
  `nibble-4` (Spec), `board-vm` (Prototype), `adjudication` (Research),
  `chief-of-staff` (Prototype) and `database` (Prototype), each with recorded
  commands, limitations, a verified timeline and existing repository paths.
- Where a fact lives only in an open pull request (Board VM `sim`, the Nib
  code-generation fixes, the Nibble-4 specification and block netlists), the page
  says so in its limitations and cites the pull request instead of a path.
- The products tests and `BUILD`/`BUILD_windows` checks now derive the expected
  page list from `data/*.product` instead of hard-coding the three seeds.
