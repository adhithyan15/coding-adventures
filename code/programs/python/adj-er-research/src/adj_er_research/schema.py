"""Toy ER finding schema and UTF-8 candidate segmentation."""

import re

GROUPS = {
    "symptom": ("chest_pressure", "dyspnea", "confusion", "sweating"),
    "neuro": ("unilateral_weakness", "speech_change"),
    "measurement": ("glucose", "ecg"),
    "timeline": ("sudden_onset", "last_known_well"),
}
EXPERT = {field: expert for expert, fields in GROUPS.items() for field in fields}
VALUES = dict.fromkeys(EXPERT, ("present", "absent", "uncertain"))
VALUES.update(
    glucose=("low", "not_low", "uncertain"),
    ecg=("concerning", "nonconcerning", "uncertain"),
)
SEPARATOR = re.compile(
    rb" [|/;] | \xc2\xb7 |;\r?\n|\r?\n(?:\xe2\x80\x94 |\xe2\x80\xa2 |\xe2\x86\x92 )?"
)
HEADER = re.compile(
    rb"^(?:[^\w\s]+ )?[A-Za-z][A-Za-z ()'-]{1,32}(?::| \xe2\x80\x94| \xe2\x86\x92) +"
)
SUBJECT = re.compile(rb"^Pt> +")
DIGITS = re.compile(rb"[0-9]+")
BYTE_FEATURE_WIDTHS = (2, 3, 4, 5)


def candidates(raw):
    """Yield half-open byte spans for candidate evidence fragments."""
    start = 0
    for end in [*(match.start() for match in SEPARATOR.finditer(raw)), len(raw)]:
        part = raw[start:end]
        left = start + len(part) - len(part.lstrip())
        right = start + len(part.rstrip())
        if left < right:
            header = HEADER.match(raw[left:right]) if start == 0 else None
            if header and not raw[left:right].lower().startswith(
                (b"family history:", b"remote history:", b"old chart:")
            ):
                left += header.end()
            subject = SUBJECT.match(raw[left:right])
            if subject:
                left += subject.end()
            if left < right:
                yield left, right
        sep = SEPARATOR.match(raw, end)
        start = sep.end() if sep else end


def byte_features(raw):
    """Return binary byte n-grams. Collapse digit runs while preserving raw spans."""
    normalized = b" " + DIGITS.sub(b"#", b" ".join(raw.lower().split())) + b" "
    return frozenset(
        normalized[i : i + width].hex()
        for width in BYTE_FEATURE_WIDTHS
        for i in range(len(normalized) - width + 1)
    )
