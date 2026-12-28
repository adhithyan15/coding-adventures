"""A deterministic, in-process fake of a GitHub Actions runner (spec CI-S25)."""

from .errors import Unresolved, WorkflowError
from .expressions import evaluate, parse
from .fakes import (
    ArtifactStore,
    ConcurrencyController,
    GhPagesRemote,
    PushFault,
    Rule,
    RunnerPool,
    ScriptedExecutor,
    StepResult,
    VirtualClock,
)
from .faults import CATALOGUE, Fault, every_step_fails, fault, simulate
from .invariants import INVARIANTS, verdicts, violations
from .model import Workflow, load_workflow
from .simulator import MAIN, RunRequest, Simulator, Trace

__all__ = [
    "CATALOGUE",
    "INVARIANTS",
    "MAIN",
    "ArtifactStore",
    "ConcurrencyController",
    "Fault",
    "GhPagesRemote",
    "PushFault",
    "Rule",
    "RunRequest",
    "RunnerPool",
    "ScriptedExecutor",
    "Simulator",
    "StepResult",
    "Trace",
    "Unresolved",
    "VirtualClock",
    "Workflow",
    "WorkflowError",
    "evaluate",
    "every_step_fails",
    "fault",
    "load_workflow",
    "parse",
    "simulate",
    "verdicts",
    "violations",
]
