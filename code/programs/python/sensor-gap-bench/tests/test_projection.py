"""Pin public report projection without copying the external member."""

from sensor_gap_comparison import (
    CandidateAttempt,
    CheckpointSlot,
    ScoreSummary,
    UciArmReport,
    UciCandidateAttempt,
    UciComparisonReport,
    UciPairedContrast,
    UciScoreRecord,
)

from sensor_gap_bench.panel import uci_document


def test_uci_projection_keeps_adverse_metrics_and_omits_payload():
    simple = UciScoreRecord(
        "test",
        "carry-forward",
        "shared",
        7,
        ScoreSummary(153, 0.20, 0.40),
        ((3, 0.30), (12, 0.35), (36, 0.40)),
        ((0, 0.10), (1, 0.30), (2, 0.20)),
        (0.10, 0.30),
    )
    candidate = UciScoreRecord(
        "test",
        "tanh4",
        "real",
        7,
        ScoreSummary(153, 0.30, 0.65),
        ((3, 0.33), (12, 0.50), (36, 0.65)),
        ((0, 0.20), (1, 0.50), (2, 0.20)),
        (0.20, 0.50),
    )
    report = UciComparisonReport(
        source_identity="owned-uci-v1",
        preprocessing_identity="owned-scaler-v1",
        schedule=(("test", 0, 0, 42, 3, 41, 45),),
        dataset_id=374,
        member_name="energydata_complete.csv",
        member_bytes=11_979_363,
        member_sha256="1" * 64,
        citation="UCI attribution",
        article_doi="article-doi",
        license_uri="https://creativecommons.org/licenses/by/4.0/",
        timezone="Europe/Brussels",
        transformation_notes=("Research-only mask reconstruction",),
        arms=(
            UciArmReport("real", ("source",), b"PRIVATE SCALER", 153, 128, "2" * 64),
        ),
        attempts=(
            UciCandidateAttempt(
                "real",
                CandidateAttempt(
                    "tanh4",
                    7,
                    "failed",
                    0,
                    1,
                    11,
                    22,
                    328,
                    (CheckpointSlot(0, b"PRIVATE DOCUMENT", "3" * 64, "pass", 16),),
                    128,
                    (256,),
                ),
            ),
        ),
        validation_scores=(),
        pooled_validation_mae=(),
        locked_simple_family="carry-forward",
        locked_simple_arm=None,
        locked_tanh4_arm="real",
        test_roster=(("carry-forward", None), ("tanh4", "real")),
        test_scores=(simple, candidate),
        paired_contrasts=(
            UciPairedContrast(
                "test", "tanh4", "real", 7, 0.1, ((3, 0.03),), ((0, 0.1),), (0.0, 0.2)
            ),
        ),
        example=None,
        training_rows_per_arm=153,
        validation_rows_per_arm=153,
        test_rows=153,
        coverage=(("train", 153),),
        fallback_counts=(("test", 0),),
        total_training_macs=22,
        checkpoint_encoded_bytes=16,
        not_measured=("runtime", "rss"),
    )
    result = uci_document(report)
    assert result["target_steps_per_role"] == {
        "train": 153,
        "validation": 153,
        "test": 153,
    }
    assert result["locks"]["tanh4_arm"] == "real"
    assert result["simple_comparison"]["test_scores"][0]["summary"]["mae"] == 0.20
    assert result["test_scores"][1]["horizon_p95"] == candidate.horizon_p95
    assert result["paired_contrasts"][0]["mean_difference"] == 0.1
    assert result["paired_contrasts"][0]["block_difference_range"] == (0.0, 0.2)
    assert result["attempts"][0]["status"] == "failed"
    assert result["attempts"][0]["checkpoints"][0] == {
        "step": 0,
        "sha256": "3" * 64,
        "parity": "pass",
        "canonical_json_bytes": 16,
    }
    assert result["provenance"]["citation"] == "UCI attribution"
    assert result["host_costs"] == "unmeasured"
    assert "example" not in result
    assert "PRIVATE" not in repr(result)
