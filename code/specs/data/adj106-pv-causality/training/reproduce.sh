#!/usr/bin/env bash
# Rebuild every data file from sources.  Network is needed only for steps 1 and 3.
# Run from this directory.  All CPU steps are single-threaded.
set -euo pipefail
cd "$(dirname "$0")"

# 1. PHEE (MIT), pinned to exact revisions (not main/master) and hash-checked before use.
HF_REV=2691a66f573da8dce0f799c07a35248947c14e10          # huggingface.co/datasets/mneb/phee
GH_REV=41489b08675d0b63a1eb7cd4f2d1946952833eb1          # github.com/ZhaoyueSun/PHEE (LICENSE)
fetch() { curl --fail --proto '=https' --proto-redir '=https' -sSL -o "$1" "$2"; }
mkdir -p raw/phee
for s in train validation test; do
  fetch raw/phee/$s.jsonl "https://huggingface.co/datasets/mneb/phee/resolve/$HF_REV/data/$s.jsonl"
done
fetch raw/phee/LICENSE.upstream "https://raw.githubusercontent.com/ZhaoyueSun/PHEE/$GH_REV/LICENSE"
(cd raw/phee && sha256sum -c - <<'HASHES'
10966bc3204b160904742d0d5cfece1f47ecb8aa5424a1b6cd34e9ad4619203d  train.jsonl
8412639db107123fca8e93be97aad9509c2d748473388a872e26cbba33cc8751  validation.jsonl
bb0c62089affb9c454cb314c3eae90f0c4f9d62707c37eace7d5e9666a58e90c  test.jsonl
0496a9a5addf622bb0b909f116a5279554f4982c4ff2f3c04cc2dfb5b7e28302  LICENSE.upstream
HASHES
)
nice -n 19 python3 ingest_phee.py --raw raw/phee --out data

# 2. Template tier (no network, deterministic from the seed)
nice -n 19 python3 synth.py --n 3000 --seed 106 --out data/template.jsonl.gz

# 3. Real Naranjo-item reports (Europe PMC, rate-limited; ~1 hour; resumable)
python3 fetch_real.py --out raw/epmc
nice -n 19 python3 extract_real.py --xml-dir raw/epmc --out data

# 4. Manifest + verification (offline)
python3 make_manifest.py
python3 verify_dataset.py data/*.jsonl.gz --xml-dir raw/epmc
python3 -m pytest -q
