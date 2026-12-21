"""Local GGUF adapter. Imported only by generation/extraction, never replay.

Reuses ADJ106's pinned teacher registry. The caller explicitly supplies the
weights path. No environment-derived model selection, HTTP endpoint, download
or remote fallback exists in this adapter.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from pathlib import Path

import core
from runtime import file_digest, read


@dataclass(frozen=True)
class Teacher:
    tag: str
    family: str
    repo: str
    revision: str
    filename: str
    licence: str
    sha256: str
    chat_suffix: str = ""

    @property
    def renderer_id(self) -> str:
        return f"{self.repo}@{self.revision}:{self.filename}"


def teachers() -> dict[str, Teacher]:
    # Declarative pins mirror ADJ106's exact model identities without loading
    # another script or mutating the interpreter's module registry. Native's
    # software snapshot includes these bytes, so pin changes cannot silently
    # enter a running generation/export invocation.
    pins = json.loads(read(Path(__file__).with_name("teacher_pins.json")))
    if pins["version"] != 1 or set(pins["teachers"]) != {"A", "B"}:
        raise core.Invalid("unsupported teacher registry")
    return {tag: Teacher(**fields) for tag, fields in pins["teachers"].items()}


def extraction_schema() -> dict:
    properties = {k: {"type": "string"} for k in core.FIELDS if k != "occurrence"}
    for name in ("subject", "predicate", "value"):
        properties[name] = {"type": "string", "pattern": "^[a-z][a-z0-9_]{0,79}$"}
    for name, choices in (("kind", core.KINDS), ("polarity", core.POLARITIES),
                          ("certainty", core.CERTAINTIES), ("time", core.TIMES)):
        properties[name] = {"type": "string", "enum": list(choices)}
    properties["predicate"] = {"type": "string", "enum": ["symptom", "condition", "medication", "allergy",
                               "measurement", "procedure", "duration", "demographic", "other"]}
    alternatives = []
    for kind, certainty in (("fact", "certain"), ("uncertainty", "possible"), ("query", "unknown")):
        bound = dict(properties, kind={"type": "string", "const": kind}, certainty={"type": "string", "const": certainty})
        bound["polarity"] = ({"type": "string", "const": "unknown"} if kind == "query"
                             else {"type": "string", "enum": ["affirmed", "denied"]})
        alternatives.append({"type": "object", "properties": bound,
                             "required": [k for k in core.FIELDS if k != "occurrence"], "additionalProperties": False})
    item = {"oneOf": alternatives}
    discard = {"type": "object", "properties": {"quote": {"type": "string"},
               "occurrence": {"type": "integer"}, "reason": {"type": "string"}},
               "required": ["quote", "occurrence", "reason"], "additionalProperties": False}
    return {"type": "object", "properties": {"items": {"type": "array", "items": item, "maxItems": 64},
            "discards": {"type": "array", "items": discard, "maxItems": 32}},
            "required": ["items", "discards"], "additionalProperties": False}


class LocalModel:
    def __init__(self, weights: Path, teacher: str = "B", threads: int = 2, gpu_layers: int = 0):
        registry = teachers()
        chosen = registry[teacher]
        actual = file_digest(weights)
        if actual != chosen.sha256:
            raise core.Invalid("weights do not match the pinned permissive teacher")
        if not 1 <= threads <= 64:
            raise core.Invalid("threads must be in 1..64")
        if not -1 <= gpu_layers <= 999:
            raise core.Invalid("gpu layers must be in -1..999")
        import llama_cpp
        self.engine = llama_cpp.Llama(model_path=str(weights), n_ctx=4096, n_threads=threads,
                                     n_threads_batch=threads, seed=117, n_gpu_layers=gpu_layers, verbose=False)
        self.metadata = {"kind": "local_open_weights", "model": chosen.renderer_id, "weights_sha256": actual,
                         "licence": chosen.licence, "runtime": f"llama-cpp-python=={llama_cpp.__version__}",
                         "system": llama_cpp.llama_print_system_info().decode(), "threads": threads,
                         "context": 4096, "temperature": 0, "seed": 117, "gpu_layers": gpu_layers,
                         "adapter_sha256": core.digest(read(Path(__file__)))}
        self.suffix = chosen.chat_suffix
        self.here = Path(__file__).resolve().parent

    def complete(self, prompt: str, payload: str, schema: dict, max_tokens: int) -> str:
        response = self.engine.create_chat_completion(
            messages=[{"role": "system", "content": prompt}, {"role": "user", "content": payload + self.suffix}],
            response_format={"type": "json_object", "schema": schema},
            temperature=0, top_k=1, seed=117, max_tokens=max_tokens,
        )
        if response["choices"][0].get("finish_reason") == "length":
            raise core.Invalid("local model output was truncated")
        return response["choices"][0]["message"]["content"]

    def extract(self, source: bytes) -> tuple[bytes, dict]:
        if not 1 <= len(source) <= 4096:
            raise core.Invalid("first local demo supports short notes of 1..4096 bytes")
        prompt = read(self.here / "extract.prompt.md")
        # JSON delimiting keeps raw note bytes out of the system instruction.
        payload = {"medical_note": source.decode()}
        attempts = []
        for _ in range(3):
            raw = self.complete(prompt.decode(), json.dumps(payload, ensure_ascii=False), extraction_schema(), 1500)
            attempt = {"raw": raw}
            attempts.append(attempt)
            try:
                validated = core.validate(source, json.loads(raw))
                if not validated["complete"]:
                    raise core.Invalid("uncovered meaningful source text: " + repr([g["quote"] for g in validated["uninterpreted"]]))
                break
            except (ValueError, core.Invalid) as error:
                attempt["validation_error"] = str(error)
                payload = {"medical_note": source.decode(), "previous_output": raw, "validation_error": str(error),
                           "request": "Return a new complete extraction of the original note, correcting the stated violation."}
        metadata = dict(self.metadata, prompt_sha256=core.digest(prompt),
                        schema_sha256=core.digest(core.canonical(extraction_schema())), attempts=attempts)
        return raw.encode(), metadata

    def render(self, specification: dict) -> tuple[bytes, dict]:
        prompt = read(self.here / "render.prompt.md")
        schema = {"type": "object", "properties": {"text": {"type": "string"}},
                  "required": ["text"], "additionalProperties": False}
        raw = self.complete(prompt.decode(), json.dumps(specification, sort_keys=True), schema, 512)
        result = json.loads(raw)
        source = core.text(result["text"], "rendered note", 4096).encode()
        return source, dict(self.metadata, prompt_sha256=core.digest(prompt), raw_completion=raw)
