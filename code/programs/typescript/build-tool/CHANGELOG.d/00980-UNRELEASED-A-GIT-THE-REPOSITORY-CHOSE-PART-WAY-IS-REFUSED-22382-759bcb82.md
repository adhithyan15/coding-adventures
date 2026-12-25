## Unreleased - a git the repository chose part-way is refused (#22382)

`resolveGit` compared only where a lookup ended. Two layouts passed, though in
both the repository chose the program (the Go, Python and Ruby ports refused
them already):

- a chain through the repository that ends outside it
  (`/opt/bin/git` -> `repo/tools/git` -> `/tmp/x`);
- a `PATH` directory under an outside alias that the repository turns into a
  symlink out (`/x/link/out`, with `/x/link` -> repo and `repo/out` -> `/tmp`).

Now:

- the entry is walked one name and one symlink hop at a time (`walksOutside`),
  and every directory a name is read from must be outside the repository;
- "inside" is also decided by identity (`sharesDirWith`, device and inode), not
  only by spelling, and the root is compared both as given and resolved;
- a repository directory that cannot be resolved refuses every git, instead of
  falling back to the spelling. `capture()` now builds the environment before
  it looks for git, so such a root still reports "no git ceiling".

Git's environment also sets `LC_ALL=C`, as the Go build tool's does.
