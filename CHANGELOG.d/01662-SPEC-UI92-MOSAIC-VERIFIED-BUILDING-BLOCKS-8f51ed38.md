### Added

- **UI92: Mosaic as verified building blocks** (`code/specs/UI92-mosaic-verified-building-blocks.md`),
  a VER audit of Mosaic and a plan to recast it. Five parallel audits covered
  the compiler core, the eight emitters, the runtimes and hosts, the component
  layer, and the non-Rust ports with CI. Their reports are kept in
  `code/specs/data/ui92-audit/`. The spec records 22 findings (15 filed as
  issues #22266 and #22272–#22287, including an HTML-backend XSS and a
  resolver denial of service), sets eleven rules for the recast (contracts,
  no direct platform dependency, simulated hosts with fault plans, budgets,
  typed stage contracts, injected and audited capabilities, fail-closed gates,
  no reaching around, one implementation per concern, size limits, the P12
  finding protocol), lays out the block ladder from foundations to apps,
  defines when a code block and a component are done, designs the platform
  ports and the per-platform `Kit` that generated views call, and orders the
  work in nine phases starting with one vertical pilot. Eight owner decisions
  are open as issues #22288–#22295. Nothing is implemented.
