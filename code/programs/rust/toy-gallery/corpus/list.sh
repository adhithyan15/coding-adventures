#!/usr/bin/env bash
# Print the list `toy-gallery sweep` reads, for a corpus root holding
# fetched/, unpacked/ and derived/.
#
#   list.sh <root>
#
# Every file is listed (the sweep ignores what is not a picture and opens zips
# and zip windows itself), except source tarballs, which unpack.sh has already
# opened. Derived files come from variants.tsv, which also names twins.
set -euo pipefail

[[ $# -eq 1 && -d $1 ]] || { echo "usage: list.sh <root>" >&2; exit 1; }
cd -- "$1"
find fetched unpacked -type f ! -name '*.tar.gz' | LC_ALL=C sort
cat derived/variants.tsv
