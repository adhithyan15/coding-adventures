"""CPU byte readers with a resident router and on-demand specialist pages."""

import json
from collections import OrderedDict
from functools import lru_cache
from math import fsum

from .schema import GROUPS, byte_features, candidates

features = lru_cache(maxsize=4096)(byte_features)


def feature_score(weights, grams):
    return fsum(weights.get(gram, 0.0) for gram in grams) / max(len(grams), 1) ** 0.5


def score(head, grams):
    return head["weight"] * feature_score(head["ngrams"], grams) + head["bias"]


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


class Pool:
    def __init__(self, root, limit=1):
        if limit < 1:
            raise ValueError("expert limit must be at least one")
        self.root = root
        self.limit = limit
        self.router = load(root / "router.json")
        overlay = root / "selective.json"
        self.selective = load(overlay) if overlay.is_file() else None
        if self.selective is not None and "assertion_mlp" in self.selective:
            raise ValueError(
                "Legacy resident MLP export. Re-export with the paged trainer."
            )
        self.prose_reader = (self.selective or {}).get("prose_reader")
        self.enclosure = (self.selective or {}).get("enclosure")
        self._enclosure_request = None
        self.inline = None
        profile = root / "inline.json"
        if profile.exists():
            from .inline_overlay import load_profile

            self.inline = load_profile(profile)
            if self.prose_reader is None:
                raise ValueError("inline profile requires a prose reader")
        self.resident = OrderedDict()
        self.loaded = set()

    def page(self, expert, events):
        def record(action, name):
            events.append(
                {"event": action, "expert": name, "resident": list(self.resident)}
            )

        if expert in self.resident:
            self.resident.move_to_end(expert)
            record("hit", expert)
        else:
            if len(self.resident) >= self.limit:
                evicted = next(iter(self.resident))
                del self.resident[evicted]
                record("evict", evicted)
            page = load(self.root / f"{expert}.json")
            if self.inline is not None:
                from .inline_overlay import load_expert

                page["_inline_reader"] = load_expert(self.root, expert, self.inline)
            self.resident[expert] = page
            record("reload" if expert in self.loaded else "load", expert)
            self.loaded.add(expert)
        page = self.resident[expert]
        if self._enclosure_request is not None:
            self._enclosure_request.score_page(expert, page)
        return page

    def _read_expert(self, expert, spans, events):
        reader = self.page(expert, events)
        facts = []
        for span, grams in spans:
            margin, label = max(
                (score(head, grams) - head["threshold"], label)
                for label, head in reader.items()
                if not label.startswith("_")
            )
            if margin >= 0:
                field, value = label.split(":")
                facts.append({"field": field, "value": value, "span": list(span)})
        return facts

    def read(self, text, *, always_all=False):
        if self.enclosure is None:
            return self._read(text, always_all=always_all)
        from .enclosed import EnclosureRequest

        request = EnclosureRequest(text.encode("utf-8"), self.enclosure)
        if not request.options:
            return self._read(text, always_all=always_all)
        self._enclosure_request = request
        try:
            result = self._read(text, always_all=always_all)
            result["facts"] = request.combine(result["facts"])
            return result
        finally:
            self._enclosure_request = None

    def _read(self, text, *, always_all=False):
        if self.prose_reader is not None:
            from .prose import read_prose
            from .prose_router import route, segments

            if len(list(segments(text))) > len(list(candidates(text.encode("utf-8")))):
                routed, scores = route(text, self.router["_prose_router"])
                routes = list(GROUPS) if always_all else routed
                return {
                    **read_prose(self, text, routes),
                    "router_scores": scores,
                    "reader": "prose",
                }

        if self.selective is not None:
            from .selective import read_selective

            return read_selective(self, text, always_all=always_all)
        raw = text.encode("utf-8")
        spans = [(span, features(raw[span[0] : span[1]])) for span in candidates(raw)]
        scores = {
            expert: max((score(head, grams) for _, grams in spans), default=None)
            for expert, head in self.router.items()
        }
        routes = [
            expert
            for expert in GROUPS
            if spans
            and (always_all or scores[expert] >= self.router[expert]["threshold"])
        ]
        events, facts = [], []
        for expert in routes:
            facts.extend(self._read_expert(expert, spans, events))
        facts.sort(key=lambda fact: (fact["field"], fact["span"]))
        return {
            "input": text,
            "routes": routes,
            "router_scores": scores,
            "cache_events": events,
            "facts": facts,
        }
