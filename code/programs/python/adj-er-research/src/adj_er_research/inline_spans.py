"""Bounded candidate spans over the original UTF-8 byte buffer."""

import re
from bisect import bisect_right
from math import sqrt
from zlib import crc32

import numpy as np

from .prose import NEG, POS, SIGNALS, UNC

WORD_PATTERN = re.compile(r"\w+(?:['’‑–-]\w+)*|[^\w\s]")
PARAGRAPH = re.compile(r"\n\s*\n")
SCOPE = re.compile(
    r"\b(?:prior|earlier|previous|remote|historical|history|family|mother|father|"
    r"aunt|visitor|teaching|example|template|training|hypothetical|if|"
    r"transcribed|incorrect|corrected|chart|disregard|mistake)\b",
    re.IGNORECASE,
)
CURRENT = re.compile(
    r"\b(?:today|current|currently|this visit|on arrival|now|presently|bedside)\b",
    re.IGNORECASE,
)
CONTENT = 512
EDGE = 256
DIM = CONTENT + EDGE + len(SIGNALS) + 15


def edge_feature(kind, text):
    return CONTENT + crc32(f"{kind}:{text}".encode()) % EDGE


def content_features(word):
    word = re.sub(r"\d+", "#", word.casefold())
    raw = b" " + word.encode() + b" "
    hashes = {crc32(raw) % CONTENT}
    for size in (2, 3, 4):
        hashes.update(
            crc32(raw[i : i + size]) % CONTENT for i in range(len(raw) - size + 1)
        )
    return frozenset(hashes), word


class Note:
    def __init__(self, text):
        self.text = text
        self.raw = text.encode()
        tokens = list(WORD_PATTERN.finditer(text))
        offsets = [0]
        for char in text:
            offsets.append(offsets[-1] + len(char.encode()))
        self.char_starts = [token.start() for token in tokens]
        self.char_ends = [token.end() for token in tokens]
        self.starts = [offsets[i] for i in self.char_starts]
        self.ends = [offsets[i] for i in self.char_ends]
        self.words = [token[0] for token in tokens]
        self.paragraphs = [m.start() for m in PARAGRAPH.finditer(text)]
        features = [content_features(word) for word in self.words]
        self.content = [f[0] for f in features]
        self.normalized = [f[1] for f in features]

    def proposals(self, max_tokens):
        for start in range(len(self.starts)):
            paragraph = bisect_right(self.paragraphs, self.char_starts[start])
            stop = (
                self.paragraphs[paragraph]
                if paragraph < len(self.paragraphs)
                else len(self.text)
            )
            for end in range(start, min(start + max_tokens, len(self.words))):
                if self.char_ends[end] > stop:
                    break
                yield start, end

    def byte_span(self, token_span):
        a, b = token_span
        return self.starts[a], self.ends[b]

    def dense(self, spans):
        result = np.zeros((len(spans), DIM), dtype=np.float32)
        for row, (left, right) in zip(result, spans, strict=True):
            self.write_features(row, left, right)
        return result

    def write_features(self, row, left, right):
        inside_ids = set().union(*self.content[left : right + 1])
        row[list(inside_ids)] = 2.0 / sqrt(len(inside_ids))
        first, last = self.normalized[left], self.normalized[right]
        indices = {edge_feature("first", first), edge_feature("last", last)}
        for offset in (-2, -1, 0, 1):
            for name, pivot in (("start", left), ("end", right + 1)):
                pos = pivot + offset
                word = self.normalized[pos] if 0 <= pos < len(self.words) else "<edge>"
                indices.add(edge_feature(f"{name}{offset}", word))
        if left != right:
            indices.add(
                edge_feature("start-pair", f"{first} {self.normalized[left + 1]}")
            )
            indices.add(
                edge_feature("end-pair", f"{self.normalized[right - 1]} {last}")
            )
        row[list(indices)] = 0.55
        inside = self.text[self.char_starts[left] : self.char_ends[right]].casefold()
        prefix_begin = self.char_starts[max(0, left - 12)]
        suffix_end = self.char_ends[min(len(self.words) - 1, right + 6)]
        prefix = self.text[prefix_begin : self.char_starts[left]].casefold()
        suffix = self.text[self.char_ends[right] : suffix_end].casefold()
        flags = [
            *(bool(signal.search(inside)) for signal in SIGNALS),
            bool(NEG.search(inside)),
            bool(UNC.search(inside)),
            bool(POS.search(inside)),
            bool(SCOPE.search(inside)),
            bool(SCOPE.search(prefix)),
            bool(SCOPE.search(suffix)),
            bool(CURRENT.search(inside)),
            bool(CURRENT.search(prefix)),
            bool(CURRENT.search(suffix)),
            bool(NEG.search(prefix[-24:])),
            bool(UNC.search(suffix[:24])),
            not self.words[left][0].isalnum(),
            not self.words[right][-1].isalnum(),
            min(2, (right - left + 1) / 8),
            min(2, len(inside) / 45),
        ]
        row[CONTENT + EDGE :] = flags
