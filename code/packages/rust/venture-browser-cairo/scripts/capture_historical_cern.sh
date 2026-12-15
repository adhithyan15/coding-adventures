#!/usr/bin/env bash
set -euo pipefail

repo_root="$(git rev-parse --show-toplevel)"
if [[ "$(uname -s)" != Linux ]]; then
  echo "this capture is the Linux Cairo ASCII baseline" >&2
  exit 2
fi
out_dir="${1:-$repo_root/target/venture-cern-capture}"
source_file="$repo_root/code/packages/rust/venture-browser-cairo/tests/fixtures/cern-theproject-2013.txt"
image_file="$out_dir/historical-cern-project.png"
product_image="$repo_root/code/sites/products/data/screenshots/venture/historical-cern-project.png"

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo_root/target/venture-capture}"
export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
mkdir -p "$out_dir"

(cd "$repo_root/code/packages/rust" && cargo run --locked -p venture-browser-cairo --example capture_historical_cern -- "$out_dir")

python3 - "$repo_root" "$source_file" "$image_file" "$product_image" "$out_dir/capture-manifest.json" <<'PY'
import hashlib
import json
import platform
import subprocess
import sys
from pathlib import Path

repo_root, source_arg, image_arg, product_image_arg, manifest_arg = map(Path, sys.argv[1:])
source = source_arg.read_bytes()
image = image_arg.read_bytes()
product_image = product_image_arg.read_bytes()
product_json = json.loads((repo_root / "code/sites/products/data/venture.product").read_text(encoding="utf-8"))
product_shot = next(shot for shot in product_json["screenshots"] if shot["src"].endswith("/historical-cern-project.png"))
source_sha256 = hashlib.sha256(source).hexdigest()
assert len(source) == 2217, f"unexpected pinned source length: {len(source)}"
assert source.isascii(), "pinned source now exceeds the printable ASCII capture profile"
assert source_sha256 == "d78ac003f36a0ed898bcda19b10daaf5a928a250014fbb4a1daa823ef4e6b71b", "pinned page source digest changed"

def command_output(*args):
    try:
        return subprocess.check_output(args, text=True, stderr=subprocess.DEVNULL).strip()
    except (OSError, subprocess.CalledProcessError):
        return None

def font_match(pattern):
    value = command_output("fc-match", "-f", "%{family}|%{style}|%{file}", pattern)
    if value is None:
        return None
    family, style, file_name = (value.split("|", 2) + ["", "", ""])[:3]
    path = Path(file_name)
    return {
        "family": family,
        "style": style,
        "file": file_name,
        "file_sha256": hashlib.sha256(path.read_bytes()).hexdigest() if path.is_file() else None,
        "scope": "Fontconfig diagnostic only; Cairo toy-font API does not attest this physical file",
    }

manifest = {
    "format": "venture-historical-capture-v1",
    "source": {
        "url": "http://info.cern.ch/hypertext/WWW/TheProject.html",
        "archive_url": "https://web.archive.org/web/20130427093205id_/http://info.cern.ch/hypertext/WWW/TheProject.html",
        "provenance": "pinned archived response body served locally by the capture's BrowserResourceFetcher",
        "bytes": len(source),
        "sha256": source_sha256,
        "encoding": "ASCII-compatible HTML; source contains only 7-bit bytes",
    },
    "response": {"status": 200, "transport": "pinned local fixture; no live request"},
    "document_title": "The World Wide Web project",
    "capture": {
        "host": "venture-browser-cairo::CairoBrowserHost",
        "pipeline": "Venture navigation, HTML parse, layout, native Cairo shaping and Cairo paint",
        "platform": platform.platform(),
        "os": platform.system(),
        "architecture": platform.machine(),
        "cairo_build_version": command_output("pkg-config", "--modversion", "cairo"),
        "viewport": {"width": 800, "height": 600},
        "frame": "page viewport only; Venture's Mosaic/native chrome is outside this render surface",
        "requested_font_recipe": [
            {"family": "Times New Roman", "weight": 400, "style": "normal", "fontconfig_match": font_match("Times New Roman")},
            {"family": "Times New Roman", "weight": 700, "style": "normal", "fontconfig_match": font_match("Times New Roman:style=Bold")},
        ],
        "png": {
            "file": image_arg.name,
            "bytes": len(image),
            "sha256": hashlib.sha256(image).hexdigest(),
            "encoding": "raw RGBA PNG from workspace png encoder",
        },
        "product_image": {
            "file": "code/sites/products/data/screenshots/venture/historical-cern-project.png",
            "sha256": hashlib.sha256(product_image).hexdigest(),
            "encoding": "same pixels, recompressed losslessly with Pillow optimize=True",
            "alt": product_shot["alt"],
            "caption": product_shot["caption"],
        },
        "source_revision": command_output("git", "-C", str(repo_root), "rev-parse", "HEAD"),
        "command": "code/packages/rust/venture-browser-cairo/scripts/capture_historical_cern.sh",
    },
    "tested_scope": [
        "static page title and heading",
        "printable 7-bit ASCII left-to-right text with Cairo-generated glyph IDs",
        "blue underlined link text and positive link hit regions",
        "page reflow and scrolling after viewport resize",
    ],
    "limitations": [
        "Cairo supports only printable ASCII LTR in this baseline; no kerning, ligatures, bidi, complex scripts, or font fallback segmentation",
        "physical font identity is host-resolved; the Fontconfig match is diagnostic and is not renderer-attested",
        "this image is only the page viewport; it does not show Mosaic chrome",
        "the document body is pinned from an Internet Archive replay; the capture did not fetch live CERN",
        "this fixture does not demonstrate modern-web or whole-browser parity",
    ],
}
manifest_arg.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
print(f"wrote {manifest_arg}")
PY
