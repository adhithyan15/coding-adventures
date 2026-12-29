### Pin the profile machine lane refusal

- VER04y slice 8: a test feeds the shared `profile machine` lane-refusal fixture (`code/specs/fixtures/warrant-profile-machine-v1/lane-refusal.warrant`) to `parseWarrant` and pins the existing refusal (`[W0001] UnsupportedProfile at line 5:25: a profile header is not supported by the v0 pure-profile compiler`). Test only; the wording is unchanged (aligning it with the Rust W0809 sentence is #21391).
