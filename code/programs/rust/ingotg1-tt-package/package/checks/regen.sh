#!/usr/bin/env bash
# Regenerate the package from the coding-adventures commit named in PROVENANCE
# and confirm that every file listed in PROVENANCE.sha256 is byte for byte what
# the generator writes (and that the generator writes no file the list lacks).
# Run from the repository root; needs git and cargo.
# It fails closed: anything that stops the comparison (a commit that cannot be
# fetched, a branch other than main, a symlink) is a failure, never a skip.
set -euo pipefail
# A listed file must be a regular file reached through real directories only,
# so that nothing outside the repository can stand in for it.
plain_file() {
  local path=$1
  [ -f "$path" ] || return 1
  while [ "$path" != . ]; do
    [ ! -L "$path" ] || return 1
    path=$(dirname "$path")
  done
}
for f in PROVENANCE PROVENANCE.sha256; do
  plain_file "$f" || { echo "regen: $f is missing, a symlink or not a regular file"; exit 1; }
done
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
[ "$ref" = main ] || { echo "regen: source_ref must be main"; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
src="$work/src"
git init -q "$src"
git -C "$src" remote add origin "$repo"
if ! git -C "$src" fetch -q --depth 1 --filter=blob:none origin "$commit"; then
  echo "::error::regen: commit $commit is not fetchable from $repo"
  exit 1
fi
# The commit must be on main of the source repository, so the code that runs
# below is code merged there, not any object the fetch accepts.
if ! git -C "$src" fetch -q --filter=tree:0 origin "refs/heads/main:refs/remotes/origin/main" \
  || ! git -C "$src" merge-base --is-ancestor "$commit" refs/remotes/origin/main; then
  echo "::error::regen: commit $commit is not on main of $repo"
  exit 1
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
  if ! plain_file "$name"; then
    echo "regen: $name is missing, a symlink or not a regular file"
    exit 1
  fi
  mkdir -p "$pkg/$(dirname "$name")"
  # -P (--no-dereference): never copy what a link points at.
  cp -P -- "$name" "$pkg/$name"
done < PROVENANCE.sha256
# The two provenance files are not in the list; `check` compares them too.
cp -P -- PROVENANCE PROVENANCE.sha256 "$pkg/"
(cd "$src/$gen" && cargo run --locked -q -- check --out "$pkg")
echo "regen: ok (files match coding-adventures@$commit)"
