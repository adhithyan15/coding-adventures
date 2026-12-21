"""values.py -- the deterministic value reader (ADJ-PROVENANCE-GRAPH 3.4, check V7).

The extractor *points* at bytes such as ``0.04 ng/mL`` or ``5/3/2021``. It never
writes a number. This reader turns the cited bytes into a value, and the verifier
re-runs it on the span to confirm the recorded value (V7). So a value in a graph is
always reproducible from the document.

    text            node kind   value
    --------------  ----------  ------------------------------------------------
    0.04 ng/mL      Quantity    {"t": "quantity", "mag": "0.04", "unit": "ng_per_ml"}
    12 ng/L         Quantity    {"t": "quantity", "mag": "12",   "unit": "ng_per_l"}
    2021-05-03      TimeRef     {"t": "date", "y": 2021, "m": 5, "d": 3}
    5/3/2021        TimeRef     {"t": "date", "y": 2021, "m": 5, "d": 3}   (US order)
    2 days          TimeRef     {"t": "duration", "n": "2", "unit": "days"}

Rules that keep it honest:

* **Magnitudes stay strings.** ``"0.040"`` stays ``"0.040"``: no float ever rounds a
  troponin value. Comparison is the engine's job (ADJ-CONSTRAINTS), on exact decimals.
* **Units come from a table.** A unit not in the table is unreadable, and the node fails
  V7. It is never guessed. A task can pass its own table (dependency injection).
* **Dates are checked against the calendar.** ``2/30/2021`` is unreadable. The check uses
  ``datetime.date`` only as a pure calendar; nothing reads the clock.
* **Unreadable is ``None``.** The verifier turns that into a V7 failure.
"""

from __future__ import annotations

import datetime
import re

#: Surface unit (lower-cased) -> canonical unit word. Lab units first, then rates.
UNITS = {
    "ng/ml": "ng_per_ml", "ng/l": "ng_per_l", "pg/ml": "pg_per_ml", "ug/l": "ug_per_l",
    "mg/dl": "mg_per_dl", "mg/l": "mg_per_l", "u/l": "u_per_l", "iu/l": "iu_per_l",
    "%": "percent", "ms": "ms", "bpm": "per_min", "mmhg": "mmhg",
}
DURATION_UNITS = {"day": "days", "days": "days", "hour": "hours", "hours": "hours", "hr": "hours", "hrs": "hours",
                  "week": "weeks", "weeks": "weeks"}

_QUANTITY = re.compile(r"(0|[1-9][0-9]{0,11})(\.[0-9]{1,12})? ?([A-Za-z%/]{1,8})")
_ISO = re.compile(r"([0-9]{4})-([0-9]{2})-([0-9]{2})")
_US = re.compile(r"([0-9]{1,2})/([0-9]{1,2})/([0-9]{4})")
_DURATION = re.compile(r"(0|[1-9][0-9]{0,3}) ?([A-Za-z]{2,5})")


def read_quantity(text: str, units: dict[str, str] = UNITS) -> dict | None:
    m = _QUANTITY.fullmatch(text)
    if not m:
        return None
    unit = units.get(m.group(3).lower())
    if unit is None:
        return None
    return {"t": "quantity", "mag": m.group(1) + (m.group(2) or ""), "unit": unit}


def _date(y: int, mo: int, d: int) -> dict | None:
    try:
        datetime.date(y, mo, d)
    except ValueError:
        return None
    return {"t": "date", "y": y, "m": mo, "d": d}


def read_timeref(text: str) -> dict | None:
    m = _ISO.fullmatch(text)
    if m:
        return _date(int(m.group(1)), int(m.group(2)), int(m.group(3)))
    m = _US.fullmatch(text)
    if m:
        return _date(int(m.group(3)), int(m.group(1)), int(m.group(2)))
    m = _DURATION.fullmatch(text)
    if m and m.group(2).lower() in DURATION_UNITS:
        return {"t": "duration", "n": m.group(1), "unit": DURATION_UNITS[m.group(2).lower()]}
    return None


def read_value(kind: str, span_bytes: bytes, units: dict[str, str] = UNITS) -> dict | None:
    """The value of a ``Quantity`` or ``TimeRef`` node's span, or ``None`` if unreadable."""
    try:
        text = span_bytes.decode("utf-8")
    except UnicodeDecodeError:
        return None
    if kind == "Quantity":
        return read_quantity(text, units)
    if kind == "TimeRef":
        return read_timeref(text)
    return None
