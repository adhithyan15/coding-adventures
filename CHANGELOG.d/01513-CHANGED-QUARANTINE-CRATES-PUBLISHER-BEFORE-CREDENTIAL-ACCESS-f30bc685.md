### Changed: quarantine the crates publisher before credential access

Replace the tagged Cargo/auth/upload path with trusted-main raw-object
preparation and unconditional unavailable-authorization refusal. Remove the
Rust lane's publishing environment/OIDC grant and manual first-version escape.
Preserve other lanes and upstream gates. Five workflow/refusal controls and
mutation tests establish the supported literal wiring; no publication is enabled.
A qualified artifact-bound sender and hardware approval remain separate work.
