Add a CI gate for the bounded SafeX Rust qualification profiles. The job
now pins `CARGO_TERM_COLOR=never` so its strict captured-output verifier sees
raw target headings. Roll-up harness fixtures cover the SafeX selector/result
pair while retaining fail-closed behavior for selected and malformed inputs.
