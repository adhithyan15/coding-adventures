# CI: diagnose root Cargo input identity without changing it

The Windows incremental CI path now records the tracked, normalized identity
of the root `.cargo/config.toml` after checkout, after platform setup, and just
before the general build. If a Go test reports that this exact input is
missing, its failure output also records bounded directory, file, HEAD blob,
index-tag, and normalized worktree-blob facts. These checks do not restore,
create, skip, or change any repository input. They narrow the stage at which a
checkout identity changes; they do not claim to have fixed the unresolved
hosted-runner cause.
