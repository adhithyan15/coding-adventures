#!/usr/bin/env python3
"""Prototype of the UI95 component-contract gate, run on the three pilot files.

It is a PROTOTYPE: regular expressions, not the real parsers.  UI95 brick W1
replaces it with a tool built on warrant-grammar and the Mosaic parsers.  What
it shows is that every check UI95 section 4 asks for can be decided from the
files alone, and that each one fails when it should (the negative controls).

Checks (UI95 section 4):
  C1  names   every roster in a `--| [VER04aa]` line equals, as a set, what the
              component's .mil / .mll / .msl declare (both directions);
  C2  stand   every v1 stand-in declaration is the mechanical image of its
              proposed line (<Roster>_<name>, "-" as "_", pad for one name);
  C3  text    every b"hex" on a line has a t"..." twin that decodes to it;
  C4  story   every existing *.stories.json story is a `story_*` model with
              equal fixture values;
  C5  prelude the UI95 prelude block is byte-identical in every file;
  C6  shape   the checklist floor: claim groups present, a bound per operation.

Usage:  check_pilots.py <repo-root> <code/specs/contracts directory>
Exit 0 only when every check passes AND every negative control fails as required.
"""
import difflib
import json
import pathlib
import re
import sys

PKG = "code/packages/mosaic/mosaic-pkg-toolkit/src"
COMPONENTS = ("Button", "SegmentedControl", "Accordion")
CONTROL_TAGS = {"If", "Else", "For"}
NAME_LIT = re.compile(r'n"([^"\\\n]+)"')


# Each pilot lives at code/specs/contracts/<dir>/<dir>.warrant, the layout the
# repository's Warrant sweep requires (warrant-grammar tests/v0_compat.rs).
PILOT_FILES = {
    "Button": "mosaic-pilot-button/mosaic-pilot-button.warrant",
    "SegmentedControl": "mosaic-pilot-segmented-control/mosaic-pilot-segmented-control.warrant",
    "Accordion": "mosaic-pilot-accordion/mosaic-pilot-accordion.warrant",
}


def suggest(name, pool):
    near = difflib.get_close_matches(name, sorted(pool), n=1, cutoff=0.6)
    return f"; did you mean `{near[0]}`?" if near else ""


# ---------------------------------------------------------------- source side
def strip_comments(text):
    return re.sub(r"//[^\n]*", "", text)


def extract_sources(files):
    """The independent roster extractor: {roster key: set of names} from the component sources."""
    mil = strip_comments(files["mil"])
    mll = re.sub(r"\blayout\s+[A-Z][A-Za-z0-9]*\s*\{", "{", strip_comments(files["mll"]))  # the header is N25, not a tag
    out = {"mosaic.slot": set(), "mosaic.event": set(), "mosaic.part": set(), "mosaic.tag": set(),
           "mosaic.theme": set(files["msl"])}
    types = {}
    for name, ty in re.findall(r"\bslot\s+([a-z][a-z0-9-]*)\s*:\s*([^;\s][^;]*);", mil):
        out["mosaic.slot"].add(name)
        ty = " ".join(ty.split())
        types[name] = ty
        if ty.startswith("one-of "):
            out[f"mosaic.value({name})"] = {"." + v for v in ty.split()[1:]}
    for name, params in re.findall(r"\bemit\s+(on[A-Z][A-Za-z0-9]*)(?:\s*\(([^)]*)\))?\s*;", mil):
        out["mosaic.event"].add(name)
        if params.strip():
            out[f"mosaic.payload({name})"] = {p.split(":")[0].strip() for p in params.split(",")}
    for tag, part in re.findall(r"\b([A-Z][A-Za-z0-9]*)\s*(?:\[\s*([a-z][a-z0-9-]*)\s*\])?", mll):
        if tag in CONTROL_TAGS:
            continue
        out["mosaic.tag"].add(tag)
        if part:
            out["mosaic.part"].add("#" + part)
    problems = []
    for theme, text in files["msl"].items():
        text = strip_comments(text)
        parts = set()
        for part, body in re.findall(r"\bpart\s+([a-z][a-z0-9-]*)\s*\{((?:[^{}]|\{[^{}]*\})*)\}", text):
            parts.add("#" + part)
            states = set(re.findall(r"\bstate\s+([a-z][a-z0-9-]*)\s*\{", body))
            if states:
                out.setdefault(f"mosaic.state(#{part})", set()).update(states)
        if parts != out["mosaic.part"]:  # UI94 3.6: parts both ways, per theme
            problems.append(f"theme `{theme}` styles {sorted(parts ^ out['mosaic.part'])} differently from the layout")
    return out, types, problems


# --------------------------------------------------------------- warrant side
def proposed_rosters(text):
    """{roster key: (type name, [names])} from the `--| [VER04aa]` lines."""
    rosters, slots, problems = {}, None, []
    for line in text.split("\n"):
        m = re.match(r"\s*--\| \[VER04aa\]\s+(.*)$", line)
        if not m:
            continue
        body = m.group(1)
        v = re.match(r'variant (\w+) of ([a-z.]+)(?:\(n"([^"]+)"\))? = (.*)$', body)
        r = re.match(r"record (\w+) of ([a-z.]+) \((.*)\)$", body)
        p = re.match(r'payload n"([^"]+)" of mosaic\.payload\(n"([^"]+)"\): (.*)$', body)
        if v:
            key = v.group(2) + (f"({v.group(3).lstrip('#') if v.group(2) != 'mosaic.state' else v.group(3)})" if v.group(3) else "")
            rosters[key] = (v.group(1), NAME_LIT.findall(v.group(4)))
        elif r:
            fields = []
            for f in split_top(r.group(3)):
                name, ty = f.split(":", 1)
                name = name.strip()
                lit = NAME_LIT.fullmatch(name)
                fields.append((lit.group(1) if lit else name, ty.strip()))
            rosters[r.group(2)] = (r.group(1), [n for n, _ in fields])
            slots = fields
        elif p:
            if p.group(1) != p.group(2):
                problems.append(f"payload row names `{p.group(1)}` but its roster is for `{p.group(2)}`")
            rosters[f"mosaic.payload({p.group(2)})"] = ("payload", [x.strip() for x in p.group(3).split(",")])
        else:
            problems.append(f"unreadable proposed line: {body[:60]}")
    return rosters, slots, problems


def split_top(s):
    out, depth, cur = [], 0, ""
    in_str = False
    for ch in s:
        if ch == '"':
            in_str = not in_str
        if not in_str:
            if ch in "([<":
                depth += 1
            elif ch in ")]>":
                depth -= 1
            elif ch == "," and depth == 0:
                out.append(cur.strip())
                cur = ""
                continue
        cur += ch
    if cur.strip():
        out.append(cur.strip())
    return out


def stand_in(roster, name):
    return roster + "_" + name.lstrip("#.").replace("-", "_")


KERNEL = {"mosaic.role"}  # kernel rosters: fixed by the UI95 prelude, not by the component
MIL_TO_WARRANT = {"text": "Text", "bool": "Bool", "number": "Int", "list<text>": "List<Text>"}


def check_names(name, text, files):
    problems = []
    declared, types, src_problems = extract_sources(files)
    problems += src_problems
    rosters, slots, p2 = proposed_rosters(text)
    problems += p2
    for key in sorted(set(declared) | (set(rosters) - KERNEL)):
        have = set(rosters.get(key, ("", []))[1])
        want = declared.get(key, set())
        if key not in rosters and want:
            problems.append(f"[uncovered-roster] {key}: the component declares {sorted(want)} and the contract has no roster for it")
            continue
        for n in sorted(have - want):
            problems.append(f"[unknown-name] {key}: `{n}` is in {name}.warrant but the component does not declare it{suggest(n, want)}")
        for n in sorted(want - have):
            problems.append(f"[uncovered-name] {key}: the component declares `{n}` and {name}.warrant does not cover it{suggest(n, have)}")
        if len(have) != len(rosters.get(key, ("", []))[1]):
            problems.append(f"[duplicate-name] {key}: a name is listed twice")
    # slot types
    for slot, ty in (slots or []):
        mil = types.get(slot)
        if mil is None:
            continue
        want = MIL_TO_WARRANT.get(mil.replace(" ", ""))
        if mil.startswith("one-of "):
            want = "".join(w.capitalize() for w in slot.split("-"))
        if want != ty:
            problems.append(f"[type-mismatch] slot `{slot}` is `{mil}` in the .mil and `{ty}` in the contract (expected `{want}`)")
    return problems, rosters, slots


def check_stand_ins(text, rosters, slots):
    problems = []
    v1 = {m.group(1): [c.split("(")[0].strip() for c in m.group(2).split("--")[0].split("|")]
          for m in re.finditer(r"^  variant (\w+) = (.*)$", text, re.MULTILINE)}
    for ty, names in rosters.values():
        if ty in ("Slots", "payload"):
            continue
        want = [stand_in(ty, n) for n in names]
        if len(names) == 1:
            want.append(ty + "_v1_pad")
        if v1.get(ty) != want:
            problems.append(f"[stand-in] variant {ty}: v1 line has {v1.get(ty)}, the proposed line means {want}")
    rec = re.search(r"^  record Slots\((.*)\)$", text, re.MULTILINE)
    got = [f.split(":")[0].strip() for f in split_top(rec.group(1))] if rec else None
    want = [n.replace("-", "_") for n, _ in (slots or [])]
    if got != want:
        problems.append(f"[stand-in] record Slots: v1 fields {got}, the proposed line means {want}")
    return problems


ESC = re.compile(r'\\(u\{([0-9a-fA-F]{1,6})\}|n|r|t|0|\\|")')


def decode(t):
    return ESC.sub(lambda m: chr(int(m.group(2), 16)) if m.group(2) else
                   {"n": "\n", "r": "\r", "t": "\t", "0": "\0", "\\": "\\", '"': '"'}[m.group(1)], t).encode()


def check_text(text):
    problems, pairs = [], 0
    for no, line in enumerate(text.split("\n"), 1):
        if line.lstrip().startswith("--"):
            continue
        code, _, twin = line.partition("  -- [VER04l] ")
        hexes = [h for h in re.findall(r'b"([0-9a-f]*)"', code)]
        if not twin:
            if any(hexes):
                problems.append(f"[text-twin] line {no}: a non-empty b\"...\" has no t\"...\" twin")
            continue
        texts = re.findall(r't"((?:[^"\\]|\\.)*)"', twin)
        marked = hexes if len(hexes) == len(texts) else [h for h in hexes if h]
        if len(marked) != len(texts):
            problems.append(f"[text-twin] line {no}: {len(hexes)} byte literals and {len(texts)} twins")
            continue
        for h, t in zip(marked, texts):
            pairs += 1
            if bytes.fromhex(h) != decode(t):
                problems.append(f"[text-twin] line {no}: b\"{h}\" is not t\"{t}\"")
    return problems, pairs


# ------------------------------------------------------------------- stories
def models(text):
    return {m.group(1): m.group(2).split("  -- ")[0].strip()
            for m in re.finditer(r"^  model (\w+)\(\) -> [\w<>]+ = (.*)$", text, re.MULTILINE)}


def value(expr, env):
    expr = expr.strip()
    if expr in ("true", "false"):
        return expr == "true"
    if re.fullmatch(r"\d+", expr):
        return int(expr)
    m = re.fullmatch(r"0 - (\d+)", expr)
    if m:
        return -int(m.group(1))
    m = re.fullmatch(r'b"([0-9a-f]*)"', expr)
    if m:
        return bytes.fromhex(m.group(1)).decode("utf-8")
    if expr.startswith("["):
        return [value(e, env) for e in split_top(expr[1:-1])]
    m = re.fullmatch(r"(\w+)\(\)", expr)
    if m:
        return value(env[m.group(1)], env)
    m = re.fullmatch(r"[A-Z][a-z]+_(\w+)", expr)  # a stand-in: <Roster>_<name>
    if m:
        return m.group(1).replace("_", "-")
    raise ValueError(f"not a fixture value: {expr[:50]}")


def check_stories(text, slots, stories_json):
    problems, matched = [], 0
    env = models(text)
    names = [n for n, _ in (slots or [])]
    for story in json.loads(stories_json)["stories"]:
        model = "story_" + re.sub(r"[^a-z0-9]+", "_", story["name"].lower()).strip("_")
        if model not in env:
            problems.append(f"[story] `{story['name']}` exists in the stories file and has no `{model}` model{suggest(model, [k for k in env if k.startswith('story_')])}")
            continue
        try:
            args = [value(a, env) for a in split_top(re.fullmatch(r"Slots\((.*)\)", env[model]).group(1))]
        except Exception as e:  # noqa: BLE001 - a prototype reports and continues
            problems.append(f"[story] {model}: {e}")
            continue
        got = dict(zip(names, args))
        for k, v in story["fixtures"].items():
            if k not in got:
                problems.append(f"[story] `{story['name']}` fixture key `{k}` is not a slot{suggest(k, names)}")
            elif got[k] != v:
                problems.append(f"[story] `{story['name']}`.{k}: the stories file has {v!r}, the contract has {got[k]!r}")
        matched += 1
    return problems, matched, sum(1 for k in env if k.startswith("story_")), sum(1 for k in env if k.startswith("hostile_"))


def prelude(text):
    m = re.search(r"  -- >>> UI95 prelude 1.*?-- <<< UI95 prelude 1 <<<", text, re.DOTALL)
    return m.group(0) if m else None


def check_shape(text):
    problems = []
    ops = re.findall(r"^  op (\w+)\(", text, re.MULTILINE)
    for op in ops:
        if not re.search(rf"^  bound {op}:$", text, re.MULTILINE):
            problems.append(f"[shape] operation `{op}` has no bound")
    claims = re.findall(r"^  claim (\w+):$", text, re.MULTILINE)
    for group in ("render_", "a11y_", "event_", "state_", "hostile_", "paint_"):
        if not any(c.startswith(group) for c in claims):
            problems.append(f"[shape] no claim in group `{group}`")
    return problems, len(ops), len(claims)


def load(root, name):
    d = pathlib.Path(root) / PKG
    return {"mil": (d / f"{name}.mil").read_text(encoding="utf-8"),
            "mll": (d / f"{name}.mll").read_text(encoding="utf-8"),
            "msl": {p.name.split(".")[1]: p.read_text(encoding="utf-8") for p in sorted(d.glob(f"{name}.*.msl"))},
            "stories": (d / f"{name}.stories.json").read_text(encoding="utf-8")}


def check_all(name, text, files):
    problems, rosters, slots = check_names(name, text, files)
    problems += check_stand_ins(text, rosters, slots)
    p, pairs = check_text(text)
    problems += p
    p, matched, n_story, n_hostile = check_stories(text, slots, files["stories"])
    problems += p
    p, n_ops, n_claims = check_shape(text)
    problems += p
    stats = {"rosters": len(rosters), "names": sum(len(v[1]) for v in rosters.values()), "text_pairs": pairs,
             "stories_matched": matched, "stories": n_story, "hostile": n_hostile, "ops": n_ops, "claims": n_claims}
    return problems, stats


def mutate_contract(text, old, new):
    """Apply one edit to the contract, never to a plain `--` comment line."""
    lines = text.split("\n")
    for i, line in enumerate(lines):
        plain_comment = line.lstrip().startswith("--") and not line.lstrip().startswith("--|")
        if not plain_comment and old in line:
            lines[i] = line.replace(old, new, 1)
            return "\n".join(lines)
    assert old in text, old  # an edit that spans a line break
    return text.replace(old, new, 1)


# One negative control = (label, which file to mutate, old, new, text the diagnostic must contain).
CONTROLS = {
    "Button": [
        ("contract misspells a part", "warrant", 'n"#button"', 'n"#buton"', "`#buton` is in Button.warrant"),
        ("contract misspells a one-of value", "warrant", 'n".primary"', 'n".primray"', "`.primray` is in Button.warrant"),
        ("contract drops a slot", "warrant", ", disabled: Bool)", ")", "declares `disabled`"),
        ("contract misspells a state", "warrant", 'n"disabled" | n"sm"', 'n"disabeld" | n"sm"', "`disabeld` is in Button.warrant"),
        ("component adds a one-of value", "mil", "light dark ;", "light dark outline ;", "declares `.outline`"),
        ("component renames the part in the layout", "mll", "[ button ]", "[ buton ]", "declares `#buton`"),
        ("component adds an event", "mil", "emit onClick ;", "emit onClick ;\n  emit onHover ;", "declares `onHover`"),
        ("component retypes a slot", "mil", "slot disabled : bool", "slot disabled : text", "[type-mismatch] slot `disabled`"),
        ("one hex digit is wrong", "warrant", 'b"5072696d617279"', 'b"5072696d617278"', "is not t\"Primary\""),
        ("stand-in drifts from the proposed line", "warrant", "| Variant_dark", "| Variant_drak", "[stand-in] variant Variant"),
        ("a story fixture changes", "stories", '"variant": "danger"', '"variant": "warning"', "[story] `Danger`.variant"),
        ("a story exists in the stories file only", "stories", '"name": "Disabled"', '"name": "Disabld"', "no `story_disabld` model"),
    ],
    "SegmentedControl": [
        ("contract uses the camelCase spelling", "warrant", 'n"selected-index"', 'n"selectedIndex"', "`selectedIndex` is in SegmentedControl.warrant"),
        ("contract misspells a part", "warrant", 'n"#segmented-vertical-option-selected"', 'n"#segmented-vertical-option-slected"', "`#segmented-vertical-option-slected` is in"),
        ("component adds a part", "mll", "Row [ segmented ]", "Row [ segmented-row ]", "declares `#segmented-row`"),
        ("component adds a payload field", "mil", "emit onSelect ( index : number )", "emit onSelect ( index : number , label : text )", "declares `label`"),
        ("component uses a new tag", "mll", "Row [ segmented ]", "Stack [ segmented ]", "declares `Stack`"),
        ("a theme adds a state", "msl", "part segmented {", "part segmented {\n    state disabled { opacity : 0.5 ; }", "[uncovered-roster] mosaic.state(#segmented)"),
        ("a story fixture changes", "stories", '"selected-index": 7', '"selected-index": 6', "[story] `Eight options`.selected-index"),
    ],
    "Accordion": [
        ("contract misspells an event", "warrant", 'mosaic.event = n"onToggle"', 'mosaic.event = n"onTogle"', "`onTogle` is in Accordion.warrant"),
        ("contract drops a tag", "warrant", ' | n"Text"', "", "declares `Text`"),
        ("component drops a slot", "mil", "slot open-index : number ;", "", "`open-index` is in Accordion.warrant"),
        ("a theme misspells a part", "msl", "part accordion-body", "part accordion-bdy", "theme `light` styles"),
    ],
}


def main():
    root, pilots = sys.argv[1], pathlib.Path(sys.argv[2])
    failed = False
    preludes = set()
    for name in COMPONENTS:
        text = (pilots / PILOT_FILES[name]).read_text(encoding="utf-8")
        files = load(root, name)
        problems, stats = check_all(name, text, files)
        preludes.add(prelude(text))
        print(f"{name}.warrant: {'PASS' if not problems else 'FAIL'}  {stats}")
        for p in problems:
            print("   ", p)
        failed |= bool(problems)
        killed = 0
        for label, where, old, new, code in CONTROLS[name]:
            t, f = text, {**files, "msl": dict(files["msl"])}
            if where == "warrant":
                t = mutate_contract(t, old, new)
                assert t != text, (name, label)
            elif where == "msl":
                bare = strip_comments(f["msl"]["light"])  # edit the code, never a comment
                assert old in bare, (name, label)
                f["msl"]["light"] = bare.replace(old, new, 1)
            else:
                bare = f[where] if where == "stories" else strip_comments(f[where])
                assert old in bare, (name, label)
                f[where] = bare.replace(old, new, 1)
            got, _ = check_all(name, t, f)
            hit = [g for g in got if code in g]
            if hit:
                killed += 1
                print(f"    control caught: {label}\n        -> {hit[0]}")
            else:
                failed = True
                print(f"    CONTROL SURVIVED: {label} (expected {code}; got {got[:2]})")
        print(f"    negative controls: {killed}/{len(CONTROLS[name])} caught")
    shapes = {re.search(r"^  record Node\(.*$", (pilots / PILOT_FILES[n]).read_text(encoding="utf-8"), re.MULTILINE).group(0) for n in COMPONENTS}
    if len(shapes) != 1:
        failed = True
        print("FAIL [prelude] `record Node` differs between the files")
    else:
        print("node shape: identical in all three files")
    if len(preludes) != 1 or None in preludes:
        failed = True
        print("FAIL [prelude] the UI95 prelude block differs between the files")
    else:
        print("prelude: byte-identical in all three files")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
