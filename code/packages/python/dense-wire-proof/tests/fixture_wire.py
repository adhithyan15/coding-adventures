"""Invented cases assembled with original UTF-8 byte offsets."""


class Wire:
    def __init__(self, subject="Éla", encounter="Run-7", display=None):
        self.raw = bytearray()
        self.frames = []
        self.predictions = []
        if display is not None:
            self.put(";")
            self.put(display)
            self.put("\n")
        start = len(self.raw)
        self.put("@")
        subject_span = self.put(subject)
        self.put("/")
        encounter_span = self.put(encounter)
        self.target = {
            "span": [start, len(self.raw)],
            "subject_span": subject_span,
            "encounter_span": encounter_span,
        }
        self.subject = subject
        self.encounter = encounter

    def put(self, text):
        start = len(self.raw)
        self.raw.extend(text.encode("utf-8"))
        return [start, len(self.raw)]

    def frame(self, role, specs, subject=None, encounter=None):
        self.put("\n")
        source = self.put(role)
        subject_span = self.put(subject or self.subject)
        self.put("/")
        encounter_span = self.put(encounter or self.encounter)
        heading = [source[0], len(self.raw)]
        self.put("[")
        cells = []
        for i, (field, state, literal) in enumerate(specs):
            if i:
                self.put("|")
            field_span = self.put(field)
            state_span = self.put(state)
            literal_span = self.put(literal)
            cells.append(
                {
                    "span": [field_span[0], literal_span[1]],
                    "field_span": field_span,
                    "state_span": state_span,
                    "literal_span": literal_span,
                }
            )
        self.put("]")
        self.frames.append(
            {
                "span": [source[0], len(self.raw)],
                "heading_span": heading,
                "role_span": source,
                "subject_span": subject_span,
                "encounter_span": encounter_span,
                "cells": cells,
            }
        )
        return cells

    def predict(self, cell, owner, field, value):
        self.predictions.append(
            {"owner": owner, "field": field, "value": value, "cell_span": cell["span"]}
        )

    def payload(self, final_lf=False):
        return {
            "input": self.raw.decode("utf-8") + ("\n" if final_lf else ""),
            "target": self.target,
            "frames": self.frames,
            "predictions": self.predictions,
        }


def claim_result(result):
    return {(x["owner"], x["field"], x["value"], tuple(x["span"])) for x in result["assertions"]}
