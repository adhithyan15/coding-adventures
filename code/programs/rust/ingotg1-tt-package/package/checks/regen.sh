#!/usr/bin/env bash
# Regenerate the package from the coding-adventures commit named in PROVENANCE
# and confirm that every file listed in PROVENANCE.sha256 is byte for byte what
# the generator writes (and that the generator writes no file the list lacks).
# Run from the repository root; needs git and cargo.
set -euo pipefail
value() { sed -n -E "s/^$1=([^ ]+)\$/\1/p" PROVENANCE; }
repo=$(value source_repository)
commit=$(value source_commit)
gen=$(value generator)
ref=$(value source_ref)
# Only a full commit id and the expected repository are accepted, so the values
# can be used in commands below without quoting surprises.
[[ "$commit" =~ ^[0-9a-f]{40}$ ]] || { echo "regen: bad source_commit"; exit 1; }
[ "$repo" = "https://github.com/adhithyan15/coding-adventures" ] || { echo "regen: unexpected source_repository"; exit 1; }
[ "$gen" = "code/programs/rust/ingotg1-tt-package" ] || { echo "regen: unexpected generator path"; exit 1; }
[[ "$ref" =~ ^(main|claude/[A-Za-z0-9._-]+)$ ]] || { echo "regen: source_ref must be main or a claude/ branch"; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src="$work/src"
git init -q "$src"
git -C "$src" remote add origin "$repo"
if ! git -C "$src" fetch -q --depth 1 --filter=blob:none origin "$commit"; then
  # The sync can run before the source branch is published; say so plainly.
  echo "::warning::regen: commit $commit is not (yet) fetchable from $repo; the regeneration check did not run"
  exit "${REGEN_REQUIRED:-0}"
fi
# The commit must be on the named branch of the source repository, so the code
# that runs below is code published there, not any object the fetch accepts.
if ! git -C "$src" fetch -q --filter=tree:0 origin "refs/heads/$ref:refs/remotes/origin/source" \
  || ! git -C "$src" merge-base --is-ancestor "$commit" refs/remotes/origin/source; then
  if [ "$ref" != main ] && git -C "$src" fetch -q --filter=tree:0 origin "refs/heads/main:refs/remotes/origin/source" \
    && git -C "$src" merge-base --is-ancestor "$commit" refs/remotes/origin/source; then
    echo "regen: $ref is gone but the commit is on main"
  else
    echo "regen: commit $commit is not on $ref or main of $repo"
    exit 1
  fi
fi
git -C "$src" sparse-checkout set --cone code/packages/rust "$gen"
git -C "$src" checkout -q "$commit"

# Copy exactly the listed files into an empty directory and let the generator
# compare.  `check` rejects missing, different and extra files.
pkg="$work/pkg"
mkdir -p "$pkg"
while read -r _hash name; do
  # Plain relative names only: no "..", no leading "-" or "/".
  if [[ ! "$name" =~ ^[A-Za-z0-9_.][A-Za-z0-9._/-]*$ ]] || [[ "$name" == *..* ]]; then
    echo "regen: refusing file name in PROVENANCE.sha256: $name"
    exit 1
  fi
  mkdir -p "$pkg/$(dirname "$name")"
  cp -- "$name" "$pkg/$name"
done < PROVENANCE.sha256
# The two provenance files are not in the list; `check` compares them too.
cp -- PROVENANCE PROVENANCE.sha256 "$pkg/"
(cd "$src/$gen" && cargo run --locked -q -- check --out "$pkg")
echo "regen: ok (files match coding-adventures@$commit)"
