### VER35ag standalone typed definition receiver

- Add an independent bounded typed definition inventory receiver with closed external context, exact canonical bytes and complete ordered root/index/parent/kind/payload checks.
- Keep reusable byte decoding free of host services; a separate explicit bounded-file CLI emits only unqualified identity and count descriptions.
- Add schema/refusal/no-host/CLI controls, docs and CI registration, consuming the existing shared JSON prerequisite. Native production, diagnostic-store migration and semantic/source/authentication/qualification remain separate.
