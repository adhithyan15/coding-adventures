### VER35ay standalone bounded JSON infrastructure

- Extract the shared pure JSON receiver as an independent bounded infrastructure prerequisite with explicit immutable-byte, depth, structural and integer-token limits.
- Reject duplicate keys, floats, nonfinite numbers, invalid UTF-8/grammar and unsupported limits with fixed errors; leave schema, decoded-string, canonical and authentication policies to consumers.
- Add standalone refusal controls, documentation and CI registration without migrating stores, compiler consumers or granting release authority.
