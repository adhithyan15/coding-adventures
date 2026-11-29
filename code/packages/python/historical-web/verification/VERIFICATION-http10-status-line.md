# HWEB23 Python assurance receipt

This receipt records the native Python assurance for the HTTP/1.0 status-line
profile in `code/specs/HWEB23-http10-status-line.md`.

## Evidence

- `bash BUILD` passed in `code/packages/python/historical-web`: capability
  analysis found no capabilities, Ruff passed, and all 102 package tests passed.
- The package coverage gate measured 98.64% overall. The HWEB23 runtime module
  measured 50/50 statements and 20/20 branches (100%). The package retains its
  existing 95% aggregate threshold.
- The shared vectors replayed all 14 accepted and 22 rejected cases. The
  independent byte grammar oracle checks the exact prefix, three digit bytes,
  required separator, status range, reason-octet alphabet, and final CRLF.
- Exhaustive checks covered all 1,000 three-digit status values, all 65,793
  reason byte sequences of lengths zero through two at status 200, and all 256
  substitutions at each of 15 fixed prefix/code/separator/terminator positions.
- VER05 property checks ran 512 arbitrary byte strings and 512 structured
  valid status/reason pairs. VER06 ran 4,096 mutations over 38 bounded seeds;
  inputs were capped at 256 bytes, minimization was disabled, and assertions
  required nonzero observed edges and admitted novelty. A one-iteration
  deliberate-crash control confirmed the campaign reports a known failure.
- Additional cases exercise frozen values, exact built-in input types
  (including `bool` and subclasses), type-error precedence over invalid values,
  arbitrary high reason octets, empty reasons, HT and reason spaces, CR/LF/DEL
  refusals, long reasons, whole-input consumption, and ordinary HTTP/0.9 body
  decoding as a separate profile.

Ruff was also run directly on the new test file with both `check` and
`format --check`; both passed. The Windows `BUILD_windows` front was not run in
this Linux environment.
