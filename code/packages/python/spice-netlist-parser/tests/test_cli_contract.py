import json
import subprocess
import sys
import tempfile
from pathlib import Path

from spice_netlist_parser import (
    CLI_ERROR_CODE,
    CLI_INSPECTION_SCHEMA_VERSION,
    CLI_RESULT_SCHEMA_VERSION,
    inspect_netlist_json,
    run_netlist_json,
)


def _cli_case() -> dict[str, object]:
    corpus_path = Path(__file__).resolve().parents[4] / "grammars/spice/berkeley-v1-cli-corpus.json"
    corpus = json.loads(corpus_path.read_text(encoding="utf-8"))
    assert corpus["schemaVersion"] == 1
    assert corpus["suite"] == "berkeley-v1-cli"
    return corpus["cases"][0]


def _grammar_path(name: str) -> Path:
    return Path(__file__).resolve().parents[4] / "grammars/spice" / name


def test_run_netlist_json_uses_the_shared_berkeley_cli_contract() -> None:
    case = _cli_case()
    payload = json.loads(run_netlist_json(case["deck"]))

    assert payload["schemaVersion"] == CLI_RESULT_SCHEMA_VERSION
    assert payload["title"] == case["expected"]["title"]
    assert [analysis["kind"] for analysis in payload["analyses"]] == case["expected"]["analysisKinds"]
    assert [len(analysis["records"]) for analysis in payload["analyses"]] == case["expected"][
        "recordCounts"
    ]


def test_run_netlist_json_preserves_both_nested_dc_axes() -> None:
    corpus = json.loads(_grammar_path("berkeley-v1-cli-corpus.json").read_text(encoding="utf-8"))
    case = next(case for case in corpus["cases"] if case["id"] == "nested-dc-sweep")
    payload = json.loads(run_netlist_json(case["deck"]))

    assert [analysis["kind"] for analysis in payload["analyses"]] == case["expected"]["analysisKinds"]
    assert payload["analyses"][0]["records"] == case["expected"]["records"]


def test_run_netlist_json_expands_global_temperature_cards() -> None:
    corpus = json.loads(_grammar_path("berkeley-v1-cli-corpus.json").read_text(encoding="utf-8"))
    case = next(case for case in corpus["cases"] if case["id"] == "global-temperature-op")
    payload = json.loads(run_netlist_json(case["deck"]))

    assert [analysis["index"] for analysis in payload["analyses"]] == case["expected"]["analysisIndexes"]
    assert [analysis["kind"] for analysis in payload["analyses"]] == case["expected"]["analysisKinds"]
    assert [analysis["temperatureKelvin"] for analysis in payload["analyses"]] == case["expected"]["temperatureKelvin"]
    assert [len(analysis["records"]) for analysis in payload["analyses"]] == case["expected"]["recordCounts"]
    assert [output["temperatureKelvin"] for output in payload["outputs"]] == case["expected"]["outputTemperaturesKelvin"]
    assert [measure["temperatureKelvin"] for measure in payload["measures"]] == case["expected"]["measureTemperaturesKelvin"]
    assert [measure["analysis"] for measure in payload["measures"]] == case["expected"]["measureAnalyses"]
    assert [measure["name"] for measure in payload["measures"]] == case["expected"]["measureNames"]


def test_run_netlist_json_exposes_deck_output_artifacts() -> None:
    corpus = json.loads(_grammar_path("berkeley-v1-cli-corpus.json").read_text(encoding="utf-8"))
    case = next(case for case in corpus["cases"] if case["id"] == "deck-output-artifacts")
    payload = json.loads(run_netlist_json(case["deck"]))

    assert payload["title"] == case["expected"]["title"]
    assert payload["outputs"] == case["expected"]["outputs"]
    assert payload["measures"] == case["expected"]["measures"]


def test_run_netlist_json_exposes_raw_output_artifacts() -> None:
    corpus = json.loads(_grammar_path("berkeley-v1-cli-corpus.json").read_text(encoding="utf-8"))
    case = next(case for case in corpus["cases"] if case["id"] == "raw-output-artifacts")
    payload = json.loads(run_netlist_json(case["deck"]))

    assert payload["rawfiles"] == case["expected"]["rawfiles"]
    assert payload["wrdata"] == case["expected"]["wrdata"]


def test_module_cli_runs_a_deck_file_as_json() -> None:
    corpus = json.loads(_grammar_path("berkeley-v1-cli-corpus.json").read_text(encoding="utf-8"))
    case = next(case for case in corpus["cases"] if case["id"] == "raw-output-artifacts")
    with tempfile.TemporaryDirectory() as tmp_dir:
        deck_path = Path(tmp_dir) / "raw-output.cir"
        deck_path.write_text(case["deck"], encoding="utf-8")

        completed = subprocess.run(
            [sys.executable, "-m", "spice_netlist_parser.cli", "run", "--json", str(deck_path)],
            check=False,
            capture_output=True,
            text=True,
        )

    assert completed.returncode == 0, completed.stderr
    payload = json.loads(completed.stdout)
    assert payload["title"] == case["expected"]["title"]
    assert payload["rawfiles"] == case["expected"]["rawfiles"]
    assert payload["wrdata"] == case["expected"]["wrdata"]


def test_inspection_api_and_cli_expose_the_complete_runnable_plan() -> None:
    case = _cli_case()
    expected = case["expected"]
    payload = json.loads(inspect_netlist_json(case["deck"]))

    assert payload["schemaVersion"] == CLI_INSPECTION_SCHEMA_VERSION
    assert [analysis["index"] for analysis in payload["analyses"]] == expected["analysisIndexes"]
    assert [analysis["kind"] for analysis in payload["analyses"]] == expected["analysisKinds"]

    completed = subprocess.run(
        [sys.executable, "-m", "spice_netlist_parser.cli", "inspect", "--json", "-"],
        check=False,
        capture_output=True,
        input=case["deck"],
        text=True,
    )

    assert completed.returncode == 0, completed.stderr
    assert json.loads(completed.stdout) == payload


def test_engine_backed_analysis_cards_are_inspectable_and_runnable() -> None:
    corpus = json.loads(_grammar_path("berkeley-v1-cli-corpus.json").read_text(encoding="utf-8"))
    case = next(case for case in corpus["cases"] if case["id"] == "engine-backed-analysis-plan")

    inspection = json.loads(inspect_netlist_json(case["deck"]))
    result = json.loads(run_netlist_json(case["deck"]))

    assert [analysis["index"] for analysis in inspection["analyses"]] == case["expected"][
        "analysisIndexes"
    ]
    assert [analysis["kind"] for analysis in inspection["analyses"]] == case["expected"][
        "analysisKinds"
    ]
    assert [analysis["kind"] for analysis in result["analyses"]] == case["expected"][
        "analysisKinds"
    ]


def test_module_cli_reports_a_stable_failure_code() -> None:
    corpus = json.loads(_grammar_path("berkeley-v1-cli-corpus.json").read_text(encoding="utf-8"))
    case = corpus["failureCases"][0]

    completed = subprocess.run(
        [sys.executable, "-m", "spice_netlist_parser.cli", "run", "--json", "-"],
        check=False,
        capture_output=True,
        input=case["deck"],
        text=True,
    )

    assert completed.returncode == case["expected"]["exitStatus"]
    assert completed.stderr.startswith(f"{case['expected']['diagnosticCode']}: ")
    assert completed.stderr.startswith(f"{CLI_ERROR_CODE}: ")


def test_shared_release_manifest_freezes_the_berkeley_v1_gate() -> None:
    release = json.loads(_grammar_path("berkeley-v1-release-manifest.json").read_text(encoding="utf-8"))
    core = json.loads(_grammar_path("berkeley-v1-op-corpus.json").read_text(encoding="utf-8"))
    syntax = json.loads(_grammar_path("berkeley-v1-syntax-corpus.json").read_text(encoding="utf-8"))
    cli = json.loads(_grammar_path("berkeley-v1-cli-corpus.json").read_text(encoding="utf-8"))

    gate = release["corpusGate"]
    assert release["schemaVersion"] == 1
    assert release["suite"] == "berkeley-v1-release"
    assert len(core["cases"]) >= gate["minimumCoreCaseCount"]
    assert set(gate["requiredAnalysisKinds"]) <= {case["analysis"] for case in core["cases"]}
    assert set(gate["requiredDeviceKinds"]) <= {case["kind"] for case in core["cases"]}
    assert set(gate["requiredCoreKinds"]) <= {case["kind"] for case in core["cases"]}
    assert len(syntax["cases"]) >= gate["minimumSyntaxCaseCount"]
    assert set(gate["requiredSyntaxClassifications"]) <= {
        case["classification"] for case in syntax["cases"]
    }
    assert len(cli["cases"]) >= gate["minimumCliSuccessCaseCount"]
    assert len(cli["failureCases"]) >= gate["minimumCliFailureCaseCount"]
    assert release["cli"]["result"]["schemaVersion"] == CLI_RESULT_SCHEMA_VERSION
    assert release["cli"]["failureDiagnostic"]["code"] == CLI_ERROR_CODE
