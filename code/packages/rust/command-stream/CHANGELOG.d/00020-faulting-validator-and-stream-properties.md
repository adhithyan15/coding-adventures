## [0.1.0] — first release, continued

### Added

- `testing::FaultingValidator` (feature `testing`): injects refusals, a
  refusal after N bytes, or blanket acceptance into any `JobValidator`, with
  the fault source passed in as a closure.
- Generated-case properties for PRN26 CS-P3 (an over-limit length is refused
  from the header) and CS-P5 (longest prefix wins), each with a mutant control.
