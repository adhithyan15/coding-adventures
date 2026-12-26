#!/usr/bin/env bash
# Unpack the source tarballs that fetch.sh has already verified.
#
#   unpack.sh <fetched-directory> <output-directory>
#
# CI-only deviation from IC19 4.3: the repository has no tar or gzip reader, so
# system tar is used, after checksum verification and for named members only.
set -euo pipefail

die() { echo "corpus unpack: $*" >&2; exit 1; }

[[ $# -eq 2 ]] || die "usage: unpack.sh <fetched-directory> <output-directory>"
src=$1
out=$2
[[ ! -e $out ]] || die "output directory already exists"

unpack() { # corpus archive member-pattern...
  local corpus=$1 archive=$src/$1/$2
  shift 2
  [[ -f $archive ]] || die "missing archive: $archive"
  mkdir -p -- "$out/$corpus"
  tar -xzf "$archive" -C "$out/$corpus" --no-same-owner --no-same-permissions \
    --wildcards -- "$@" || die "tar failed: $archive"
}

unpack libpng-suite libpng1.6_1.6.43.orig.tar.gz \
  '*/contrib/pngsuite/*' '*/contrib/testpngs/*' '*/LICENSE'
unpack giflib-pics giflib_5.2.2.orig.tar.gz '*.gif' '*/COPYING'
unpack libjpeg-turbo-testimages libjpeg-turbo_2.1.5.orig.tar.gz \
  '*/testimages/*' '*/LICENSE.md' '*/README.ijg'
unpack pillow-tests pillow-13.0.0.tar.gz '*/Tests/images/*' '*/LICENSE'

[[ -z $(find "$out" ! -type f ! -type d -print -quit) ]] || die "a link or special file was unpacked"
echo "corpus unpack: $(find "$out" -type f | wc -l) file(s)"
