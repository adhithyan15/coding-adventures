# Credential-free crates publisher quarantine

The publish-crates workflow lane now prepares only and refuses. It retains its
release/Rust trigger and upstream tag/judge/attestation dependencies, while
removing the release environment, OIDC grant, auth action, tagged checkout,
Cargo setup/package/publish path and registry upload/download commands.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_publisher_quarantine.py

The lane checks out main tools explicitly with credentials not persisted and
no submodules/LFS. Expected candidate source is validated and fetched as raw
objects only using fixed system Git, a cleared environment and disabled
system/global configuration, prompts, hooks, replacement objects, fsmonitor,
file/ext protocols and submodule recursion. It never checks out candidate code.
Git/runner/main metadata integrity remain preconditions.

The downloaded judged archive goes to trusted-main isolated Python preparation
with expected GitHub source and validated package/version/filename context.
Successful preparation writes metadata only. An unconditional final step emits
the unavailable-authorization error and exits1. No owner environment approval,
publishing identity, registry request or manual first-version Cargo escape is
part of this disabled lane. Invalid preparation data already fails earlier.

Five standard-library workflow controls check closed literal job/step wiring,
main source, read-only permissions and absent credential/Cargo/upload paths.
Harmless mutations must fail, actual invalid context refuses before Git fetch,
and the real final refusal script exits1 even beside forged-success marker data.
This is a regression contract, not a general YAML/shell safety proof.

Quarantine is not a completed publisher. A separately reviewed sender must bind
complete source/evidence/policy/artifact-bound hardware approval to exact
prepared bytes, contain credentials and qualify origin/redirect/response/retry
semantics. Old tagged workflows and external account/ruleset/publisher settings
are not retroactively secured. VER35x changes Rust only; VER35y separately
quarantines unsupported Python/native-Python and Ruby lanes. npm retains its
independent qualification requirements. F13 stays unavailable.
See VER35x and #21228/#21183. No registry/account/key operation occurs here.
