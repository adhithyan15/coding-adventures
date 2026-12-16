#!/usr/bin/env bash
# Rebuild every data file from sources.  Network is needed only for steps 1 and 3.
# Run from this directory.  All CPU steps are single-threaded.
set -euo pipefail
cd "$(dirname "$0")"

# 1. PHEE (MIT).  Record the hashes: they are what DATASET.md quotes.
mkdir -p raw/phee
for s in train validation test; do
  curl -sSL -o raw/phee/$s.jsonl "https://huggingface.co/datasets/mneb/phee/resolve/main/data/$s.jsonl"
done
curl -sSL -o raw/phee/LICENSE.upstream https://raw.githubusercontent.com/ZhaoyueSun/PHEE/master/LICENSE
sha256sum raw/phee/*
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
