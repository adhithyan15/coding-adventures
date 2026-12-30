"""Assemble the compact and prose CPU models into the original five pages."""

import json
from argparse import ArgumentParser
from pathlib import Path

from .pool import load
from .schema import GROUPS


def compose(compact: Path, prose: Path, router: Path, output: Path) -> None:
    alt_router = load(router)
    if alt_router["experts"] != list(GROUPS):
        raise ValueError("Prose router must have the four experts in schema order")
    packed_router = load(compact / "router.json") | {"_prose_router": alt_router}
    packed_selective = load(compact / "selective.json") | {
        "prose_reader": load(prose / "prose.json")
    }
    pages = {
        f"{group}.json": load(compact / f"{group}.json")
        | {"_span_reader": load(prose / f"{group}.json")["_span_reader"]}
        for group in GROUPS
    }
    output.mkdir(parents=True)
    pages.update({"router.json": packed_router, "selective.json": packed_selective})
    for name, page in pages.items():
        rendered = json.dumps(page, sort_keys=True, allow_nan=False, ensure_ascii=False)
        (output / name).write_text(rendered + "\n", encoding="utf-8")


def main(argv=None):
    parser = ArgumentParser(description=__doc__)
    for opt in ("compact", "prose", "router", "output"):
        parser.add_argument(f"--{opt}", required=True, type=Path)
    compose(**vars(parser.parse_args(argv)))


if __name__ == "__main__":
    main()
