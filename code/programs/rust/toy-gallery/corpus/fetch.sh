#!/usr/bin/env bash
# Fetch the corpora named by a manifest and verify every file.
#
#   fetch.sh <corpora.tsv> <destination-directory>
#
# Files land in <destination>/<corpus>/<file>. A file already there (restored
# from a cache) is verified, not trusted. A mismatch, an unlisted file or a
# malformed row ends the run: nothing is skipped or silently fetched again.
# Archives are not unpacked here.
set -euo pipefail

die() { echo "corpus fetch: $*" >&2; exit 1; }

[[ $# -eq 2 ]] || die "usage: fetch.sh <corpora.tsv> <destination-directory>"
manifest=$1
dest=$2
[[ -f $manifest ]] || die "manifest not found"
mkdir -p -- "$dest"

# The only URLs the manifest may name.
allowed='^https://(zenodo\.org/api/records/[0-9]+/files/|files\.pythonhosted\.org/packages/|archive\.ubuntu\.com/ubuntu/pool/|huggingface\.co/datasets/nyuuzyou/OpenGameArt-CC0/resolve/[0-9a-f]{40}/)[A-Za-z0-9._/-]+$'

# Hugging Face answers a pinned `resolve` URL with a redirect to its storage
# CDN, so the address the bytes finally came from is checked too. These are the
# only other hosts: the one observed today and the other name its storage has
# used. A new one fails the run until it is reviewed and added here.
redirected='^https://(us\.aws\.cdn\.hf\.co|cas-bridge\.xethub\.hf\.co)/'

# One pinned git repository, read blob by blob: no checkout, so no hooks, filters
# or symlinks. Git runs inside an empty directory of our own.
allowed_git='^git:https://github\.com/ianare/exif-samples#([0-9a-f]{40}):([A-Za-z0-9._/()-]+)$'
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT

git_blob() { # commit path output max-bytes
  if [[ ! -d $work/repo ]]; then
    git init --quiet --bare "$work/repo"
  fi
  git -C "$work/repo" cat-file -e "$1^{commit}" 2>/dev/null ||
    git -C "$work/repo" fetch --quiet --depth 1 https://github.com/ianare/exif-samples "$1" ||
    die "git fetch failed"
  [[ $(git -C "$work/repo" cat-file -s "$1:$2") == "$4" ]] || die "size mismatch: $2"
  git -C "$work/repo" cat-file blob "$1:$2" > "$3"
}

verify() { # file size md5-or-dash sha256
  [[ -f $1 && ! -L $1 ]] || die "$1 is not a regular file"
  [[ $(stat -c %s -- "$1") == "$2" ]] || die "size mismatch: $1"
  [[ $3 == - || $(md5sum < "$1") == "$3  -" ]] || die "MD5 mismatch: $1"
  [[ $(sha256sum < "$1") == "$4  -" ]] || die "SHA-256 mismatch: $1"
}

declare -A listed=()
count=0
while IFS=$'\t' read -r corpus name size md5 sha256 offset license url extra || [[ -n ${corpus:-} ]]; do
  [[ -z $corpus || $corpus == \#* ]] && continue
  [[ $corpus =~ ^[a-z0-9][a-z0-9-]*$ ]] || die "unsafe corpus name in manifest"
  [[ $name =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]] || die "unsafe file name in manifest"
  [[ $size =~ ^[1-9][0-9]{0,8}$ ]] || die "bad size for $name"
  [[ $md5 == - || $md5 =~ ^[0-9a-f]{32}$ ]] || die "bad MD5 for $name"
  [[ $sha256 =~ ^[0-9a-f]{64}$ ]] || die "bad SHA-256 for $name"
  [[ $offset == - || $offset =~ ^(0|[1-9][0-9]{0,11})$ ]] || die "bad offset for $name"
  [[ -n $license ]] || die "no license for $name"
  [[ ($url =~ $allowed || $url =~ $allowed_git) && $url != *..* ]] || die "URL not allowed for $name"
  [[ -z ${extra:-} ]] || die "extra column for $name"
  key="$corpus/$name"
  [[ -z ${listed[$key]:-} ]] || die "duplicate row for $key"
  listed[$key]=1
  target="$dest/$key"
  mkdir -p -- "$dest/$corpus"
  if [[ ! -e $target && ! -L $target ]]; then
    if [[ $url =~ $allowed_git ]]; then
      [[ $offset == - ]] || die "a range of a git blob: $key"
      git_blob "${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}" "$target.part" "$size"
      verify "$target.part" "$size" "$md5" "$sha256"
      mv -- "$target.part" "$target"
      count=$((count + 1))
      continue
    fi
    range=()
    [[ $offset == - ]] || range=(--range "$offset-$((offset + size - 1))")
    # --retry honours Retry-After, which Hugging Face sends with its 429.
    from=$(curl --fail --silent --show-error --location --max-redirs 5 \
      --proto '=https' --proto-redir '=https' \
      --retry 5 --retry-max-time 900 --connect-timeout 30 --max-time 900 \
      --max-filesize "$size" "${range[@]}" \
      --write-out '%{url_effective}' \
      --output "$target.part" -- "$url") || die "download failed: $key"
    # Not printed: a CDN address carries a signed token.
    [[ $from == "$url" || $from =~ $redirected ]] || die "redirected to a host not allowed: $key"
    verify "$target.part" "$size" "$md5" "$sha256"
    mv -- "$target.part" "$target"
  fi
  verify "$target" "$size" "$md5" "$sha256"
  count=$((count + 1))
done < "$manifest"

[[ $count -gt 0 ]] || die "the manifest lists no files"
while IFS= read -r -d '' path; do
  [[ -n ${listed[${path#"$dest"/}]:-} ]] || die "unlisted file in the corpus directory: $path"
done < <(find "$dest" -mindepth 1 ! -type d -print0)
echo "corpus fetch: $count file(s) verified"
