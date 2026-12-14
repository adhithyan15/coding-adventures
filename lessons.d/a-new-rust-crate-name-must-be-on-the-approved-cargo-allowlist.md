---
category: Supply chain & CI pinning
---

# A new Rust crate name must be on the approved cargo allowlist; prefer an approved crate such as libc over adding a name

**What went wrong.** `ca-assurance-report` gained `rustix` (unix only) for a single no-follow file open. Every local check passed, but the "Repo-wide metadata contracts" job failed: `code/scripts/third_party_dependency_policy.py` refuses any crate name that is not in `code/specs/data/third-party-dependencies/rust-allowlist.json` ("New dependency names require explicit review: rustix"). The approved set may only shrink without the owner's review.

**The fix.** `std::fs::OpenOptions` with `std::os::unix::fs::OpenOptionsExt::custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)` does the same open; the standard library already sets `O_CLOEXEC`. `libc` is on the allowlist, so no new name was needed. The standalone program lock files then gain only `libc`. The capability analyzer counts any `libc::` path, even a constant, as `ffi:call`, so the crate's `required_capabilities.json` needs an `ffi`/`call` entry with target `libc` (targets allow only letters, digits and `_-./*`), followed by `--generate-module` and `--emit-cert`.

**What to do differently.** Before adding any crate, run `python3 code/scripts/third_party_dependency_policy.py check --ecosystem cargo --base-ref origin/main`. Reach first for `std` and for an already-approved crate. A genuinely new name needs the owner's explicit review, not a quiet allowlist edit.
