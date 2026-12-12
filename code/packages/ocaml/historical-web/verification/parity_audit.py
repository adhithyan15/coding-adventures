"""Optional complete HWEB00 arena comparison against the Python reference.

Builds a temporary streaming OCaml CLI with the pinned compiler and compares
the full node and attribute arenas for the shared corpus and deterministic
generated inputs. The protocol transports Unicode code points as six-digit
hex records so no layer can silently normalize or reinterpret strings.
"""

from __future__ import annotations

import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
PACKAGE = HERE.parent
ROOT = PACKAGE.parents[3]
PYTHON_SRC = ROOT / "code/packages/python/historical-web/src"
FIXTURE = ROOT / "code/specs/fixtures/historical-web-v1/vectors.json"
SEED = 0x48454218


def python_arena(source: str) -> dict[str, object]:
    """Flatten the independent Python tree to HWEB20's public arena shape."""
    from historical_web.html_tags_1992 import Element, parse_html_tags_1992

    nodes: list[dict[str, object]] = []
    attributes: list[dict[str, object]] = []

    def siblings(items: list[object], parent: int) -> int:
        first = previous = -1
        for item in items:
            index = len(nodes)
            if first < 0:
                first = index
            if previous >= 0:
                nodes[previous]["next_sibling_index"] = index
            previous = index
            if isinstance(item, str):
                nodes.append(
                    {
                        "kind": "text",
                        "parent_index": parent,
                        "first_child_index": -1,
                        "next_sibling_index": -1,
                        "tag": None,
                        "text": item,
                        "first_attribute_index": -1,
                        "attribute_count": 0,
                    }
                )
                continue
            if not isinstance(item, Element):
                raise TypeError(f"unexpected Python HWEB node: {type(item)!r}")
            first_attr = len(attributes) if item.attributes else -1
            attributes.extend(
                {"name": name, "value": value}
                for name, value in item.attributes.items()
            )
            nodes.append(
                {
                    "kind": "element",
                    "parent_index": parent,
                    "first_child_index": -1,
                    "next_sibling_index": -1,
                    "tag": item.tag,
                    "text": None,
                    "first_attribute_index": first_attr,
                    "attribute_count": len(item.attributes),
                }
            )
            nodes[index]["first_child_index"] = siblings(item.children, index)
        return first

    roots = parse_html_tags_1992(source)
    first_root = siblings(roots, -1)
    return {
        "nodes": nodes,
        "attributes": attributes,
        "root_count": len(roots),
        "first_root": first_root,
    }


def documents() -> list[str]:
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    result = [case["source"] for case in fixture["html-tags-1992"]]
    result.append(
        bytes.fromhex(fixture["exchanges"][0]["response_hex"]).decode("ascii")
    )
    if len(result) != 14:
        raise SystemExit(f"expected 14 shared documents, found {len(result)}")
    return result


def generated() -> list[str]:
    rng = random.Random(SEED)
    focused = [
        "<!-- comment <P> -->left",
        "<XMP>&lt;\r\n</xMp><LISTING>a&amp;b</LISTING>",
        "<PLAINTEXT>literal &amp; </plaintext>",
        "<A HREF=/first HREF=/second NAME TYPE='' TYPE=x>anchor</A>",
        "<A HREF=/kept TYPE='unfinished>fallback",
        "é水😀 &amp;lt; <TITLE>nested <A HREF=/x>scopes</TITLE>",
        "<UL><LI>one<DL><DT>term<DD>definition</DL><LI>two</UL>",
        "<!-- unterminated <P> text",
        "<!DOCTYPE html><P>declaration remains text",
        "<A HREF==x NAME='n' TYPE=t>attribute recovery</A>",
    ]
    pieces = [
        "text",
        "é水😀",
        "&lt; &amp;lt; &#65; &quot;",
        "<P>",
        "<LI>",
        "</LI>",
        "<UL>",
        "</UL>",
        "<MENU>",
        "</MENU>",
        "<DIR>",
        "</DIR>",
        "<DL>",
        "<DT>",
        "<DD>",
        "</DL>",
        "<H1>",
        "</H1>",
        "<A HREF=/x NAME='n' TYPE=t>",
        "<A HREF==x>",
        "</A>",
        "<XMP>",
        "</XMP>",
        "<LISTING>",
        "</LISTING>",
        "<PLAINTEXT>",
        "<!-- <P> -->",
        "<future x='>'>",
        "</unknown>",
        "<",
        "<1",
        "<?x?>",
        "&lt;",
        "\r\n",
        "\x00",
    ]
    result = list(focused)
    while len(result) < 5000:
        result.append("".join(rng.choice(pieces) for _ in range(rng.randint(1, 9))))
    return result


def wire_encode(source: str) -> str:
    return "".join(f"{ord(char):06x}" for char in source)


ADAPTER = r"""open Coding_adventures_historical_web

let json_string value =
  let b = Buffer.create (String.length value + 2) in
  Buffer.add_char b '"';
  String.iter (function
    | '"' -> Buffer.add_string b "\\\""
    | '\\' -> Buffer.add_string b "\\\\"
    | '\b' -> Buffer.add_string b "\\b"
    | '\012' -> Buffer.add_string b "\\f"
    | '\n' -> Buffer.add_string b "\\n"
    | '\r' -> Buffer.add_string b "\\r"
    | '\t' -> Buffer.add_string b "\\t"
    | c when Char.code c < 0x20 -> Buffer.add_string b (Printf.sprintf "\\u%04x" (Char.code c))
    | c -> Buffer.add_char b c) value;
  Buffer.add_char b '"'; Buffer.contents b

let optional_string = function None -> "null" | Some value -> json_string value
let int value = string_of_int value

let decode line =
  let length = String.length line in
  if length mod 6 <> 0 then failwith "invalid protocol length";
  let b = Buffer.create length in
  for index = 0 to (length / 6) - 1 do
    let scalar = int_of_string ("0x" ^ String.sub line (index * 6) 6) in
    if scalar > 0x10ffff || (scalar >= 0xd800 && scalar <= 0xdfff) then
      failwith "invalid protocol scalar";
    Buffer.add_utf_8_uchar b (Uchar.of_int scalar)
  done;
  Buffer.contents b

let render source = match parse_html_tags1992 source with
| Error _ -> failwith "unexpected invalid generated UTF-8"
| Ok document ->
  let nodes = ref [] in
  let rec collect index = match node_at document index with
    | _ when index >= node_count document -> ()
    | None -> failwith "node_count exceeds node_at domain"
    | Some node ->
      let kind = match node.kind with Text -> "text" | Element -> "element" in
      let item = Printf.sprintf
        "{\"kind\":%s,\"parent_index\":%s,\"first_child_index\":%s,\"next_sibling_index\":%s,\"tag\":%s,\"text\":%s,\"first_attribute_index\":%s,\"attribute_count\":%s}"
        (json_string kind) (int node.parent_index) (int node.first_child_index)
        (int node.next_sibling_index) (optional_string node.tag) (optional_string node.text)
        (int node.first_attribute_index) (int node.attribute_count) in
      nodes := item :: !nodes; collect (index + 1)
  in collect 0;
  let attributes = ref [] in
  let rec collect_attributes index = match attribute_at document index with
    | _ when index >= attribute_count document -> ()
    | None -> failwith "attribute_count exceeds attribute_at domain"
    | Some attribute ->
      attributes := Printf.sprintf "{\"name\":%s,\"value\":%s}"
        (json_string attribute.name) (optional_string attribute.value) :: !attributes;
      collect_attributes (index + 1)
  in collect_attributes 0;
  Printf.sprintf "{\"nodes\":[%s],\"attributes\":[%s],\"root_count\":%d,\"first_root\":%d}"
    (String.concat "," (List.rev !nodes)) (String.concat "," (List.rev !attributes))
    (root_count document) (first_root document)

let () = try while true do
  let line = read_line () in print_endline (render (decode line))
done with End_of_file -> ()
"""


def run(
    command: list[str],
    payload: str,
    label: str,
    *,
    cwd: Path | None = None,
) -> list[str]:
    try:
        result = subprocess.run(
            command,
            cwd=cwd,
            input=payload,
            text=True,
            capture_output=True,
            timeout=180,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise SystemExit(f"{label} failed or timed out: {error}") from error
    if result.returncode:
        raise SystemExit(f"{label} exited {result.returncode}: {result.stderr[-3000:]}")
    return result.stdout.splitlines()


def main() -> None:
    sys.path.insert(0, str(PYTHON_SRC))
    module = "coding_adventures_historical_web"
    source_dir = PACKAGE / "src"
    interface_source = source_dir / f"{module}.mli"
    implementation_source = source_dir / f"{module}.ml"
    for source in (interface_source, implementation_source):
        if not source.is_file():
            raise SystemExit(f"OCaml source not found: {source}")
    backend = os.environ.get("OCAML_BACKEND", "byte").lower()
    if backend not in {"byte", "native"}:
        raise SystemExit("OCAML_BACKEND must be 'byte' or 'native'")
    compiler_name = "ocamlc" if backend == "byte" else "ocamlopt"
    compiler_env = "OCAMLC" if backend == "byte" else "OCAMLOPT"
    pinned = (
        Path("/workspace/.coding-adventures-tools/ocaml-toolchain/switch/_opam/bin")
        / compiler_name
    )
    compiler = os.environ.get(compiler_env) or (
        str(pinned) if pinned.is_file() else shutil.which(compiler_name)
    )
    if compiler is None:
        raise SystemExit(
            f"{compiler_name} is required (set {compiler_env} to its executable)"
        )
    version = run([compiler, "-version"], "", "OCaml version")[0]
    if version != "5.2.1":
        raise SystemExit(f"expected pinned OCaml 5.2.1, found {version}")
    cases = documents() + generated()
    with tempfile.TemporaryDirectory(prefix="hweb20-parity-") as directory:
        temporary = Path(directory)
        adapter = temporary / "parity_adapter.ml"
        adapter.write_text(ADAPTER, encoding="utf-8")
        interface = temporary / f"{module}.mli"
        implementation = temporary / f"{module}.ml"
        shutil.copyfile(interface_source, interface)
        shutil.copyfile(implementation_source, implementation)
        executable = temporary / "hweb-parity-worker"
        interface_cmi = temporary / f"{module}.cmi"
        implementation_object = (
            temporary / f"{module}.{'cmo' if backend == 'byte' else 'cmx'}"
        )
        run(
            [
                compiler,
                "-w",
                "-a",
                "-c",
                "-o",
                str(interface_cmi),
                str(interface),
            ],
            "",
            "OCaml interface compilation",
            cwd=temporary,
        )
        run(
            [
                compiler,
                "-w",
                "-a",
                "-I",
                str(temporary),
                "-c",
                "-o",
                str(implementation_object),
                str(implementation),
            ],
            "",
            "OCaml implementation compilation",
            cwd=temporary,
        )
        run(
            [
                compiler,
                "-w",
                "-a",
                "-I",
                str(temporary),
                "-o",
                str(executable),
                str(implementation_object),
                str(adapter),
            ],
            "",
            "OCaml worker linking",
            cwd=temporary,
        )
        payload = "".join(wire_encode(case) + "\n" for case in cases)
        actual = run([str(executable)], payload, "OCaml parity worker")
    if len(actual) != len(cases):
        raise SystemExit(
            f"OCaml worker returned {len(actual)} lines for {len(cases)} inputs"
        )
    for index, (source, line) in enumerate(zip(cases, actual, strict=True)):
        expected = python_arena(source)
        try:
            decoded = json.loads(line)
        except json.JSONDecodeError as error:
            raise SystemExit(f"invalid OCaml JSON at case {index}: {error}") from error
        if decoded != expected:
            raise SystemExit(
                f"HWEB00 parity mismatch at case {index}: {source!r}\n"
                f"expected={expected!r}\nactual={decoded!r}"
            )
    print(
        f"HWEB20 parity matched={len(cases)} seed=0x{SEED:08x} "
        f"ocaml={version} backend={backend}"
    )


if __name__ == "__main__":
    main()
