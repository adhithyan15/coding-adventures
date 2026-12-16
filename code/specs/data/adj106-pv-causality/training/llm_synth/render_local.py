"""render_local.py -- render renderer-view batches with a LOCAL open-weights model (not run in this change).

    ADJ106_MODELS=/models nice -n 19 python3 render_local.py --teacher A --batch batches/batch_00.jsonl --out out_00.jsonl

For each line of a ``make_specs.py --batches`` file it asks the local model (``prompt.md`` as the system
prompt, the spec view as the user turn) for one JSON line ``{"spec_id", "text", "quotes"}`` and writes it
to ``--out``.  ``ingest.py --renderer-model <Teacher.renderer_id>`` then accepts or rejects each line.
A line the model garbles is written as ``{"spec_id": ..., "error": ...}`` and rejected by ingest.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))

from llm import TEACHERS, Renderer  # noqa: E402


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--teacher", choices=sorted(TEACHERS), required=True)
    ap.add_argument("--batch", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--prompt", default=str(HERE / "prompt.md"))
    ap.add_argument("--limit", type=int, default=0, help="render only the first N specs (0 = all)")
    a = ap.parse_args()
    system = Path(a.prompt).read_text(encoding="utf-8")
    r = Renderer(TEACHERS[a.teacher]).load()
    n = 0
    with open(a.batch, encoding="utf-8") as fin, open(a.out, "w", encoding="utf-8") as fout:
        for line in fin:
            if not line.strip():
                continue
            view = json.loads(line)
            raw = r.render(system, json.dumps(view, sort_keys=True, ensure_ascii=False))
            try:
                obj = json.loads(raw)
                if not isinstance(obj, dict):
                    raise ValueError("renderer output is not a JSON object")
                if obj.get("spec_id") != view["spec_id"]:
                    raise ValueError("spec_id changed")
            except (ValueError, RecursionError) as e:
                obj = {"spec_id": view["spec_id"], "error": f"unparseable renderer output: {e}"}
            # ensure_ascii=True: a lone surrogate in model output must not abort a multi-hour batch;
            # ingest's charset gate rejects anything non-ASCII after decoding anyway.
            fout.write(json.dumps(obj, sort_keys=True, ensure_ascii=True) + "\n")
            n += 1
            if a.limit and n >= a.limit:
                break
    print(n, "specs rendered ->", a.out, "renderer_id:", TEACHERS[a.teacher].renderer_id)


if __name__ == "__main__":
    main()
