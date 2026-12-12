Register `haskell/historical-web` as an exact consumer of the shared HWEB-00
vectors. The fallback hash inputs and Kiln repository inputs now track only
`code/specs/fixtures/historical-web-v1/vectors.json`; the Haskell test package
retains its separate pbt-v1 corpus input registration.
