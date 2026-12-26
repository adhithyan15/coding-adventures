### SafeX qualification no longer pins exact input fingerprints

`code/scripts/safex_rust_qualification.py` and SAFEX16:

- remove `EXPECTED_INPUT_IDENTITIES`, the hand-kept Git blob and SHA-256 pins
  on 14 inputs including the workspace `Cargo.toml` and `Cargo.lock`, so a
  lockfile change no longer edits the script or conflicts with other PRs;
- require all listed inputs to match the source commit's tree at preflight,
  and keep comparing the recorded identities again after Cargo has run;
- refuse an input that is a symlink or sits under a symlinked directory, and
  read Git objects with `--no-replace-objects`;
- keep the two Cargo config SHA-256 pins and the toolchain version check.
