### Added required capability qualification to the release floor

- Add unconditional VER35d F13 to the trusted release gate for every supported publication lane. No independently qualified verifier handoff is wired yet: eligibility is blocked with `not-run`/`incomplete`, independently of behavior tier, builder flags, diagnostic modes or owner signatures.
- Preserve existing floors, computed tiers, diagnostic documentation and hardware authorization. Add public-mode refusal controls and a local execution of the workflow attestation refusal step; no credentials or registry actions are involved. Tracked in #21181.
