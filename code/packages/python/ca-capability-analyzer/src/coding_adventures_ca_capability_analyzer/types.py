"""Data structures and capability constants for ca-capability-analyzer (VER08/VER15).

Pure Python with zero external dependencies.
"""

from __future__ import annotations

from dataclasses import asdict, dataclass
from typing import Any

# Canonical Capabilities
CAP_FS_READ = "fs:read"
CAP_FS_WRITE = "fs:write"
CAP_NET_CLIENT = "net:client"
CAP_NET_SERVER = "net:server"
CAP_PROCESS_EXEC = "process:exec"
CAP_FFI_UNSAFE = "ffi:unsafe"
CAP_DYNAMIC_EVAL = "dynamic:eval"
CAP_REGEX_RE = "regex:re"
CAP_ENV_READ = "env:read"
CAP_ENV_WRITE = "env:write"
CAP_TIME_READ = "time:read"
CAP_TIME_SLEEP = "time:sleep"
CAP_RAND_READ = "rand:read"
CAP_THREAD_SPAWN = "thread:spawn"

# CWE-400 Bounds
MAX_FILES = 10_000
MAX_FILE_BYTES = 10 * 1024 * 1024  # 10 MiB per file
MAX_TOTAL_BYTES = 100 * 1024 * 1024  # 100 MiB total
MAX_AST_NODES = 500_000

ALL_CAPABILITIES: frozenset[str] = frozenset(
    {
        CAP_FS_READ,
        CAP_FS_WRITE,
        CAP_NET_CLIENT,
        CAP_NET_SERVER,
        CAP_PROCESS_EXEC,
        CAP_FFI_UNSAFE,
        CAP_DYNAMIC_EVAL,
        CAP_REGEX_RE,
        CAP_ENV_READ,
        CAP_ENV_WRITE,
        CAP_TIME_READ,
        CAP_TIME_SLEEP,
        CAP_RAND_READ,
        CAP_THREAD_SPAWN,
    }
)


@dataclass(frozen=True)
class Finding:
    """Security or capability audit finding."""

    file_path: str
    line: int
    col: int
    cwe: str  # e.g. "CWE-1333", "CWE-674", "CWE-78", "CWE-94", "CWE-22", "CAP001"
    message: str
    capability: str | None = None
    severity: str = "error"  # "error" | "warning"

    def to_dict(self) -> dict[str, Any]:
        """Convert finding to dictionary."""
        d = asdict(self)
        if self.capability is None:
            del d["capability"]
        return d


# How to treat a device finding the manifest does not declare (Spec 13 S3/S5).
DEVICE_MODE_REPORT = "report"  # print it as not passed; exit status unchanged
DEVICE_MODE_ENFORCE = "enforce"  # fail on it
DEVICE_MODES = (DEVICE_MODE_REPORT, DEVICE_MODE_ENFORCE)


@dataclass(frozen=True)
class DeviceFinding:
    """One device finding; ``capability`` is None for UNRESOLVED."""

    file_path: str
    line: int
    col: int
    capability: str | None
    message: str

    @property
    def label(self) -> str:
        return self.capability or "UNRESOLVED"

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


@dataclass(frozen=True)
class Manifest:
    """Validated required_capabilities.json manifest."""

    package: str
    version: int
    capabilities: frozenset[str]
    justification: str
    is_explicit: bool

    def covers(self, cap: str) -> bool:
        """Check if capability is covered by declared set."""
        return cap in self.capabilities


@dataclass(frozen=True)
class AnalysisReport:
    """Aggregated analysis report for a package or file."""

    package_path: str
    files_scanned: int
    capabilities_detected: frozenset[str]
    capabilities_declared: frozenset[str]
    undeclared_capabilities: frozenset[str]
    findings: tuple[Finding, ...]
    passed: bool
    # Report-only device findings: not passed, but ``passed`` (the exit status)
    # ignores them until Spec 13 S5.
    device_findings: tuple[DeviceFinding, ...] = ()

    def to_dict(self) -> dict[str, Any]:
        """Convert report to JSON-serializable dictionary."""
        out = {
            "package_path": self.package_path,
            "files_scanned": self.files_scanned,
            "capabilities_detected": sorted(self.capabilities_detected),
            "capabilities_declared": sorted(self.capabilities_declared),
            "undeclared_capabilities": sorted(self.undeclared_capabilities),
            "findings": [f.to_dict() for f in self.findings],
            "passed": self.passed,
        }
        if self.device_findings:
            # Never shown as a pass; the enforced verdict is kept beside it.
            out["passed"] = False
            out["enforced_passed"] = self.passed
            out["device_findings"] = [f.to_dict() for f in self.device_findings]
        return out

    def render_text(self) -> str:
        """Render a human-readable text summary."""
        det_str = ", ".join(sorted(self.capabilities_detected)) or "none (pure)"
        dec_str = ", ".join(sorted(self.capabilities_declared)) or "none (pure)"
        lines = [
            f"=== Capability Analysis Report: {self.package_path} ===",
            f"Files Scanned: {self.files_scanned}",
            f"Capabilities Detected: {det_str}",
            f"Capabilities Declared: {dec_str}",
        ]
        if self.undeclared_capabilities:
            und_str = ", ".join(sorted(self.undeclared_capabilities))
            lines.append(f"UNDECLARED CAPABILITIES: {und_str}")
        if self.findings:
            lines.append(f"Findings ({len(self.findings)}):")
            for f in self.findings:
                cap_info = f" [{f.capability}]" if f.capability else ""
                loc = f"{f.file_path}:{f.line}:{f.col}"
                sev = f.severity.upper()
                lines.append(f"  {loc} [{sev}] {f.cwe}{cap_info}: {f.message}")
        verdict = "PASS" if self.passed else "FAIL"
        if self.device_findings:
            lines.append(
                f"Device findings ({len(self.device_findings)}), report-only "
                "until Spec 13 S5:"
            )
            for d in self.device_findings:
                loc = f"{d.file_path}:{d.line}:{d.col}"
                lines.append(f"  {loc} [NOT PASSED] {d.label}: {d.message}")
            if self.passed:
                verdict = "NOT PASSED (report-only; exit status unchanged)"
        lines.append(f"Verdict: {verdict}")
        return "\n".join(lines)
