## [Unreleased] - verify the Turing papers corpus end to end

- Run the historical papers query through the Adj CLI and compare all 26
  answers, sections, and 38 source spans with the original claim records.
- Replay every paper claim with `adj-verify` and require a failed verdict
  when a supporting byte offset moves.
