"""e1_pins.py -- every value the E1 evaluator refuses to be told (README 19.2, 19.13-19.15).

A freeze record is written by a person or a program *after* the fact, so it cannot be the
authority on what the inputs should have been. If the evaluator took the expected digest of
``reports.jsonl`` from the freeze record, a freeze record written around a tampered file
would pass. So the values fixed by the README live here, in code, and the freeze record must
*repeat* them; a disagreement in either direction is a refusal::

    README / results/*.json  --->  e1_pins.py  <---must equal---  phase_freeze_2018.json
                                       |
                                       +---must equal--- the bytes on disk

``test_e1.py`` checks each value here against the committed file it was copied from.

Why a dataclass and not bare constants: the tests run the whole evaluator on synthetic data,
which has other digests. They pass their own ``Pins``. The command line has no way to do
that; it always uses ``PRODUCTION``.
"""

from __future__ import annotations

from dataclasses import dataclass, field

#: The one pre-registration this evaluator serves. A second read of the 2018 test split needs
#: a new dated pre-registration (19.9), which means a reviewed change to this line and, because
#: the freeze pins the evaluator's own digest, a new freeze record. There is no command-line
#: override.
PREREGISTRATION = "E1-2018"

#: 19.4: the shared 400 is drawn with this string, NOT with score.dev_sample's "|test".
SHARED_400_SEED = "adj107-llm-v1|test-2018"
#: 19.8 / 19.15: the adjudication sample of each arm.
ADJUDICATION_SEED = "adj107-adjudication-v1|test-2018|"

# 19.15 "Code carried over", plus the cross-year script added for 19.14.
CODE_SHA256 = {
    "builder/build.py": "95c8294f4c88d38f083c632a8f837a2fe19ddf6ff98653de12af509e23cb6ac6",
    "builder/groups.py": "2480c320b167edd2f738366392d42ab07f741632d8ff7f4775ab2b7b1a578c3f",
    "builder/onset.py": "c13fb9978b14d625c8b38ce5bd757a5e1decb95ccfbb55fb139f1ceedd5a495d",
    "builder/paths.py": "54a30b49cbeab5ae67a86f67fd2c967fc9aa07b61213d1ac4b02c1d6bedb6df9",
    "builder/audit.py": "994f292b1f24619cb71d8e7bf61058a4d154f89d16f56209da3a2ce1b334b629",
    "builder/crossyear.py": "c9395132ca53259d00ca6b06723e402a076e8abec73ddbd8c7f1f8fafa007e56",
    "extractor/adj107_core.py": "62b129d039d64704cfe6a9fc8a6a750b3a4df615b55cd6bc528976acbe2d7ceb",
    "extractor/dates.py": "0b32ecfceab4f87d046df8c4ad584253a8baa8f0ad8813331d89bb47de94e4f5",
    "extractor/evaluate.py": "944f531c852cec1e459f0c98ec27f52c45c09694e65a7696bc94addaefceeffe",
    "extractor/train.py": "d0f69ca14f8eb01f91af63a08969ab409d6fe53e1ed4fcf4c89e2475244066a1",
    "arms/score.py": "276611ae766de26f403b75723d32bfe15c9ee2b1263a38a1e042331b126971e3",
    "arms/llm_arm.py": "e743056d5dddae13c1db11683f8f6fcb38a1c8e690cdee3b3346447f7269cb48",
    "arms/adjudicate.py": "7458fccdae1fb48a089fefa9097ff75675d1ee0baac80df2cbea1fb5e11d16ea",
}

#: The evaluator's own files. Their digests cannot be constants (a file cannot hold its own
#: hash), so the freeze record holds them and the evaluator compares.
EVALUATOR_FILES = ("e1_pins.py", "e1_freeze.py", "e1_arms.py", "e1_score.py", "e1_adjudicate.py",
                   "e1_audit.py", "e1_run.py", "encoder_arm.py", "encoder_torch.py")

# 19.13: the encoder's files at the pinned revision (name -> (bytes, sha256)).
ENCODER_FILES = {
    "README.md": (8427, "40539466fa1117be4693b8f1fdfdac81fac3c5db472ff57bc05d013d48eafa82"),
    "config.json": (1193, "1609d59e627c33eaed524b4f01e546d42e84190a079a5a5ded84b212c41c324f"),
    "model.safetensors": (598635032, "340ac08b74eef0d7bdec2d7981a6a3d4249bf0e6aab60634b72ad02c2b8023a9"),
    "special_tokens_map.json": (694, "ea97ecdbcc73713039d8d64dbb05e3689495c96657fbd9a18f5bed381be81049"),
    "tokenizer.json": (2132967, "9fd55248d51d33976b324fc11592e28071da7d41e0e9401dfb7082e30574b7b1"),
    "tokenizer_config.json": (20810, "3cd2017ff46d0a527e5d39cae39272eccfa1f19bb9f89b05d166aab2e38354e2"),
}


@dataclass(frozen=True)
class Pins:
    """The expected inputs of one evaluation."""

    preregistration: str
    zip_sha256: str
    zip_bytes: int
    reports_sha256: str
    excluded_sha256: str
    reports_2019_sha256: str
    #: the frozen 2019 A+ weights, v1:1000 (16.6; results/2019/train_meta.json)
    frozen_weights_sha256: str
    prompt_bundle: str
    code_sha256: dict = field(default_factory=dict)
    #: test-split counts of 19.14, checked after the read so a wrong file cannot slip through
    counts: dict = field(default_factory=dict)
    #: results/2019/dev_aplus.json, A+ on dev: (phrase abstain rate, phrase wrong rate)
    dev_2019_bar: tuple = (0.0, 0.0)
    #: the encoder's files (19.13); only the tests pass others
    encoder_files: dict = field(default_factory=lambda: dict(ENCODER_FILES))


PRODUCTION = Pins(
    preregistration=PREREGISTRATION,
    zip_sha256="690e7c908ece09bd464637f7cec691002dcf8510701a1852802a1652454dd98b",
    zip_bytes=11420876,
    reports_sha256="d00f87ed1983f2d9ad38bed062cc70e84f695ac54aec5ec75c784c2a5e40c4ff",
    excluded_sha256="607d9be303c21a0e7df53ecc61199dab2726d1c0de401d60a6c72880620d98f6",
    reports_2019_sha256="87468ea0858e370a9e8e6ba98695571738569de0533fcb8065530163b264b6be",
    frozen_weights_sha256="24ecd291f1c8f444b9a92047ab4ee3bcf16a15a7514373c490f55ffe6f146a5c",
    prompt_bundle="06f39891a73e5da0619a17b751e58a7b67e2aba733acf4d6718d3bfc1e7bf45b",
    code_sha256=CODE_SHA256,
    counts={"test_rows": 5358, "p_all": 4082, "labels": 541, "excluded_rows": 20, "excluded_p_all": 17},
    dev_2019_bar=(0.0198, 0.0162),
)
