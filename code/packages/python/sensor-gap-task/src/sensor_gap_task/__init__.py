"""Small, pure sensor-gap benchmark contract and synthetic fixture tools."""

from sensor_gap_task.core import (
    generate_fixture,
    load_uci374_indoor_v1,
    mask_gap,
    parse_fixture_csv,
    split_chronologically,
    split_synthetic_fixtures,
    task_manifest,
)
from sensor_gap_task.models import (
    DropoutEvent,
    Fixture,
    GeneratorConfig,
    IndoorProfile,
    HeatPulse,
    MaskedExample,
    ModelFeatures,
    SensorRow,
    SplitAssignment,
    TaskManifest,
)

__all__ = [
    "DropoutEvent",
    "Fixture",
    "GeneratorConfig",
    "IndoorProfile",
    "HeatPulse",
    "MaskedExample",
    "ModelFeatures",
    "SensorRow",
    "SplitAssignment",
    "TaskManifest",
    "generate_fixture",
    "load_uci374_indoor_v1",
    "mask_gap",
    "parse_fixture_csv",
    "split_chronologically",
    "split_synthetic_fixtures",
    "task_manifest",
]
