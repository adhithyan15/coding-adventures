#!/usr/bin/env bash
# Make JPEG structures the fetched photographs do not have, with the pinned
# libjpeg-turbo tools.
#
#   derive.sh <cauliflower-zip> <output-directory> <photo-count>
#
# The photographs (CC BY 4.0, see ATTRIBUTION.md) are all baseline 4:2:0 with
# no restart markers and no EXIF. For the first <photo-count> of them this
# writes progressive, restart-marker, arithmetic, greyscale, other-sampling,
# low-quality and RGB encodings, plus the eight EXIF orientations of one.
# <output-directory>/variants.tsv lists every file, with its restart-free twin
# after a tab where there is one (relation M9).
set -euo pipefail

die() { echo "corpus derive: $*" >&2; exit 1; }

[[ $# -eq 3 ]] || die "usage: derive.sh <zip> <output-directory> <photo-count>"
zip=$1
out=$2
count=$3
[[ -f $zip ]] || die "missing zip"
[[ ! -e $out ]] || die "output directory already exists"
[[ $count =~ ^[1-9][0-9]{0,2}$ ]] || die "bad photo count"
for tool in djpeg cjpeg jpegtran unzip; do
  command -v "$tool" >/dev/null || die "missing tool: $tool"
done

mkdir -p -- "$out"
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT

# Member names are matched against a strict pattern before use.
unzip -Z1 -- "$zip" | { grep -E '^[A-Za-z0-9_][A-Za-z0-9_/-]*\.jpg$' || true; } |
  LC_ALL=C sort >"$scratch/names"
mapfile -t names < <(head -n "$count" "$scratch/names")
[[ ${#names[@]} -eq $count ]] || die "the zip has too few photographs"

list=$out/variants.tsv
: >"$list"
file() { printf 'derived/%s\n' "$1" >>"$list"; }
twinned() { printf 'derived/%s\tderived/%s\n' "$1" "$2" >>"$list"; }

for i in "${!names[@]}"; do
  p=p$i
  unzip -p -- "$zip" "${names[$i]}" >"$scratch/photo.jpg"
  djpeg -pnm "$scratch/photo.jpg" >"$scratch/photo.ppm"
  # Lossless rewrites of the same coefficients.
  jpegtran -copy none -outfile "$out/$p-base.jpg" "$scratch/photo.jpg"
  file "$p-base.jpg"
  jpegtran -copy none -restart 1B -outfile "$out/$p-rst-mcu.jpg" "$scratch/photo.jpg"
  twinned "$p-rst-mcu.jpg" "$p-base.jpg"
  jpegtran -copy none -restart 1 -outfile "$out/$p-rst-row.jpg" "$scratch/photo.jpg"
  twinned "$p-rst-row.jpg" "$p-base.jpg"
  jpegtran -copy none -progressive -outfile "$out/$p-prog.jpg" "$scratch/photo.jpg"
  file "$p-prog.jpg"
  jpegtran -copy none -progressive -restart 1 -outfile "$out/$p-prog-rst.jpg" "$scratch/photo.jpg"
  twinned "$p-prog-rst.jpg" "$p-prog.jpg"
  jpegtran -copy none -arithmetic -outfile "$out/$p-arith.jpg" "$scratch/photo.jpg"
  file "$p-arith.jpg"
  jpegtran -copy none -grayscale -outfile "$out/$p-grey.jpg" "$scratch/photo.jpg"
  file "$p-grey.jpg"
  # Fresh encodings of the decoded pixels.
  for sample in 1x1 2x1 1x2 4x1; do
    cjpeg -sample "$sample" -outfile "$out/$p-s$sample.jpg" "$scratch/photo.ppm"
    file "$p-s$sample.jpg"
  done
  cjpeg -quality 1 -optimize -outfile "$out/$p-q1.jpg" "$scratch/photo.ppm" 2>/dev/null
  file "$p-q1.jpg"
  cjpeg -rgb -outfile "$out/$p-rgb.jpg" "$scratch/photo.ppm"
  file "$p-rgb.jpg"
done

# EXIF orientation 1 to 8: an APP1 segment with one IFD entry, inserted right
# after the start-of-image marker.
for o in 1 2 3 4 5 6 7 8; do
  {
    head -c 2 "$out/p0-base.jpg"
    printf '\xff\xe1\x00\x22Exif\x00\x00MM\x00\x2a\x00\x00\x00\x08\x00\x01'
    printf '\x01\x12\x00\x03\x00\x00\x00\x01'
    printf "\\x00\\x0$o\\x00\\x00\\x00\\x00\\x00\\x00"
    tail -c +3 "$out/p0-base.jpg"
  } >"$out/p0-exif$o.jpg"
  file "p0-exif$o.jpg"
done

echo "corpus derive: $(wc -l <"$list") file(s) from $count photograph(s)"
