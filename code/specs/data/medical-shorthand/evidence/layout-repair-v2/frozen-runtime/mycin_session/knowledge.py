"""Capture existing MYCIN libraries with byte-grounded draft provenance.

No clinical LR is promoted to a verified medical fact. Old citations based on
summarized retrieval are replaced by inferred citations to the exact archived
rulebook statement. This proves what the program encoded, not that it is true.
All mathematical evaluation remains in the existing native ADJ engine.
"""
from __future__ import annotations

import re
from pathlib import PurePosixPath

import core

ROOTS = {"meningitis": "lib/meningitis.adj", "organisms": "diagnosis/organisms/organism-id.adj",
         "bacteremia": "diagnosis/bacteremia/source-id.adj"}
IMPORT = re.compile(rb'^\s*import "([a-zA-Z0-9_./-]+)"\s*$', re.M)
DEFINITION = re.compile(r"define\s+([a-z][a-z0-9_]*)\s*:\s*finding\s+values\s*\[([^]]+)\]")
LR = re.compile(rb"^\s*(prior|contributes|interacts)\b")
ANNOTATION = re.compile(rb"^\s*(source|trust|quote|locator|snapshot|at)\b")
TOKENS = re.compile(rb'%[^\n]*|"(?:[^"\\]|\\.)*"|[a-z_][a-z0-9_]*|.', re.S)


def captured_imports(raw):
    """Recognize all import tokens with the native string/comment lexing rules.

    We deliberately admit only standalone import lines. An import following a
    different statement, even though legal native syntax, must fail closed.
    Quoted provenance and %-comments carry no executable tokens.
    """
    matches = list(IMPORT.finditer(raw))
    admitted = []
    for token in TOKENS.finditer(raw):
        if token.group() == b"import":
            line = next((m for m in matches if m.start() <= token.start() < m.end()), None)
            if line is None:
                raise core.Invalid("clinical import outside captured standalone-line subset")
            admitted.append(line)
    return admitted


def validate_registry(registry):
    if set(registry["roots"]) != set(ROOTS) or set(registry["domains"]) != set(ROOTS):
        raise core.Invalid("invalid clinical stage registry")
    if not 1 <= len(registry["libraries"]) <= 32:
        raise core.Invalid("clinical library count budget exceeded")
    outcomes = 0
    for stage, fields in registry["domains"].items():
        if not isinstance(fields, dict) or not 1 <= len(fields) <= 32:
            raise core.Invalid("clinical field budget exceeded")
        for field, values in fields.items():
            if (not isinstance(field, str) or not core.ATOM.fullmatch(field)
                    or not isinstance(values, list) or not 1 <= len(values) <= 16
                    or any(not isinstance(v, str) or not core.ATOM.fullmatch(v) for v in values)
                    or len(set(values)) != len(values)):
                raise core.Invalid("invalid clinical finding domain")
            outcomes += len(values)
    if outcomes > 128:
        raise core.Invalid("clinical outcome budget exceeded")


def normalize_path(parent, child):
    if not child or child.startswith("/") or not re.fullmatch(r"[a-zA-Z0-9_./-]+", child):
        raise core.Invalid("unsupported clinical import")
    parts = list(PurePosixPath(parent).parent.parts)
    for part in PurePosixPath(child).parts:
        if part == "..":
            if not parts:
                raise core.Invalid("clinical import escapes source root")
            parts.pop()
        elif part != ".":
            parts.append(part)
    return "/".join(parts)


def domains(raw):
    text = raw.decode()
    result = {}
    for field, values in DEFINITION.findall(text):
        choices = [v.strip() for v in values.split(",")]
        if (not 1 <= len(choices) <= 16 or len(choices) != len(set(choices))
                or any(not core.ATOM.fullmatch(v) for v in choices)):
            raise core.Invalid("invalid legacy finding domain")
        if field in result and result[field] != choices:
            raise core.Invalid("conflicting legacy finding domain")
        result[field] = choices
    return result


def prepare_formulary(draft, gated=None):
    """Preserve the old loader's accepted edges, including prior refutations.

    The draft still lists vancomycin monotherapy for resistant pneumococcus;
    its existing gate removed that edge. Reading only the draft undoes that
    correction. Legacy 'accepted' is not independently verified medical truth.
    """
    if gated is None:
        return {"status": "research_unconfirmed", "drugs": draft["drugs"], "combinations": draft.get("combinations", [])}
    if set(gated["drugs"]) != set(draft["drugs"]):
        raise core.Invalid("legacy formulary gate drug set differs from draft")
    drugs = {}
    for name, row in gated["drugs"].items():
        drugs[name] = {**{k: row[k] for k in ("csf_penetrant", "contraindications", "betalactam", "tier", "dose")},
                       "covers": row["covers_accepted"], "legacy_gate_row": row}
    return {"status": "research_unconfirmed", "drugs": drugs, "combinations": gated.get("combinations", [])}


def annotate(raw, name):
    """Rebind numeric clauses to a saved statement, keeping their computation."""
    raw.decode()
    lines = raw.splitlines(keepends=True)
    out, i, offset, active = [], 0, 0, False
    while i < len(lines):
        line = lines[i]
        if LR.match(line):
            block = line
            j = i + 1
            while j < len(lines) and lines[j].strip().startswith((b"and ", b"for ", b"when ")):
                block += lines[j]
                j += 1
            snippet = block.strip()
            start = offset + len(block) - len(block.lstrip())
            occurrence = sum(raw[k:k + len(snippet)] == snippet for k in range(start))
            span = core.anchor(raw, snippet.decode(), occurrence)
            if span["start"] != start:
                raise core.Invalid("rule citation does not round trip")
            out += [block.rstrip() + b"\n", ("    " + core.citation(span, "Unconfirmed archived MYCIN " + name) + "\n").encode()]
            offset += len(block)
            i, active = j, True
        else:
            if not (active and ANNOTATION.match(line)):
                out.append(line)
            offset += len(line)
            i += 1
            if line.strip() == b"}":
                active = False
    return b"".join(out)


def capture(read_source, put, *, corrected=True):
    """Application injects exact selected source reads and content-store writes."""
    original, memo, visiting = {}, {}, set()
    all_domains = {}
    total = 0
    patch = None
    correction_source = None
    proof = read_source("proofs/cost_to_correct.py")
    correction_source = put(proof)
    if corrected:
        marker = b'INTERACTS_FIX = """'
        start = proof.index(marker) + len(marker)
        patch = proof[start:proof.index(b'"""', start)]
        if b"\\" in patch or len(patch) > 4096:
            raise core.Invalid("unsupported legacy correction literal")

    def visit(name):
        nonlocal total
        if name in memo:
            return memo[name]
        if name in visiting or len(original) + len(visiting) >= 32:
            raise core.Invalid("clinical library graph is cyclic or oversized")
        visiting.add(name)
        raw = read_source(name)
        if not 1 <= len(raw) <= 1024 * 1024:
            raise core.Invalid("clinical library exceeds source budget")
        total += len(raw)
        if total > 8 * 1024 * 1024:
            raise core.Invalid("clinical source graph exceeds byte budget")
        upstream = put(raw)
        if corrected and name == "lib/bacterial-arm.adj":
            if re.search(rb"^\s*interacts\s", raw, re.M):
                raise core.Invalid("legacy bacterial arm already has a correction")
            at = raw.rfind(b"}")
            raw = raw[:at] + b"\n" + patch + raw[at:]
        snapshot = put(raw)
        own_domains = domains(raw)
        compiled = annotate(raw, name)
        deps = []
        substitutions = {}
        for match in captured_imports(raw):
            child = normalize_path(name, match.group(1).decode())
            digest = visit(child)
            deps.append(digest)
            substitutions[match.group(1)] = digest.encode()
            for field, values in all_domains[child].items():
                if field in own_domains and own_domains[field] != values:
                    raise core.Invalid("clinical imported domains disagree")
                own_domains[field] = values
        for match in reversed(captured_imports(compiled)):
            compiled = compiled[:match.start()] + b'import "' + substitutions[match.group(1)] + b'"' + compiled[match.end():]
        digest = put(compiled)
        original[name] = {"upstream": upstream, "snapshot": snapshot, "compiled": digest, "dependencies": deps}
        memo[name], all_domains[name] = digest, own_domains
        visiting.remove(name)
        return digest

    roots = {stage: visit(name) for stage, name in ROOTS.items()}
    return {"format": "mycin_candidate_libraries_v1", "status": "research_unconfirmed",
            "roots": roots, "libraries": original, "corrected_dependency_demo": corrected,
            "correction_source": correction_source,
            "domains": {stage: all_domains[name] for stage, name in ROOTS.items()},
            "clinical_probabilities_calibrated": False,
            "citation_meaning": "exact archived program statements, not independently verified primary medical evidence"}


def clinical_program(registry, stage, projection, *, hypothetical=None, workflow=b""):
    if stage not in registry["roots"]:
        raise core.Invalid("unsupported clinical stage")
    definitions = registry["domains"][stage]
    rows = [f'import "cas/objects/{registry["roots"][stage]}"\n'.encode(), workflow]
    for field, observation in sorted(projection["accepted"].items()):
        if field not in definitions:
            continue
        value = observation["value"]
        if value not in definitions[field]:
            raise core.Invalid("observation outside captured clinical vocabulary")
        for evidence in observation["evidence"]:
            span = evidence["item"]["span"]
            rows.append((f"observe {field}({value})\n    " + core.citation(span, "Interpreted local source, unconfirmed") + "\n").encode())
    if hypothetical is not None:
        field, value, span = hypothetical
        if field not in definitions or value not in definitions[field] or field in projection["accepted"]:
            raise core.Invalid("counterfactual would contradict an accepted observation")
        rows.append((f"observe {field}({value})\n    " + core.citation(span, "Hypothetical branch, not patient evidence") + "\n").encode())
    return b"".join(rows)
