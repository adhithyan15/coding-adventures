# D171 mixed nullary-role and WX-F driver snapshot

`code/packages/rust/d171_role_driver/evidence/test-manifest.json` is copied
byte-for-byte from the successful actual Warrant writer test. The captured
command was:

```text
PATH=/home/agent/.cargo/bin:$PATH CARGO_TARGET_DIR=/tmp/cargo-target-vos-d171-profile CARGO_BUILD_JOBS=2 cargo test --release --manifest-path code/packages/rust/Cargo.toml -p coding_adventures_warrant_grammar --test d171_role_driver_evidence -- --nocapture
```

It ran from the D171 host-evidence worktree. The retained complete output is
`/tmp/vos-d171-role-driver-writer-final.log` (SHA-256
`f78181af3f6fd203ef5424a7ee0fb7a24d88ac17f64fff6d9d6d908f5ad2dc7d`). The
manifest SHA-256 is
`e4f4ae7cd3f09dfb6321a6ed67f9681bcc81898e36496c89415a753fdf268bfc`; native
source is `b71ee20c5c1546264901dba590a7cabd7e9362ca64f970730148fd049780d4bc`,
Warrant spec is `ef27b3752292b2f98d0c5eab45ad3658896c2619d48e380bce885c3fb4f5d68f`,
and raw bindings are `05996acc8f3252e047e5dd891a10f831e23fb305b3a2606f91d4a61dfb0bc6a5`.
The files are checked against the exact producer inputs in the report test.

The driver claim uses two distinct chunks, each at most 16 bytes, and compares
the WX-F `digest_chunks` result with the independent direct `sum1` export over
their concatenation. The five declared driver fault controls all pass against
that bounded fixture profile. An earlier unbounded/self-comparison attempt is
retained as `/tmp/vos-d171-role-driver-writer.log`; it exposed the fixture's
tautological claim, which could not detect altered driver behavior. This
replacement is specifically a host-boundary registration test. Its simple
fixture accumulator is not SHA-1 and makes no production algorithm claim.

The nullary `start` operation's actual selected example records one attempted,
completed, admitted call and a passing `evidenced` status. WX-F driver rows are
retained as diagnostics, with no state-role credit. This snapshot does not
claim a full section-8 report, analyzer proof, or compiled-code assurance.
