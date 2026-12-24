"""Deterministic canonical JSON project manifest and SHA-256 content-addressed
clip references (``AUD10``).

All manifest construction, parsing, and serialization runs in memory under
``WorkBudget``, enforcing ``MAX_MANIFEST_BYTES = 16 MiB``, ``MAX_ASSETS = 16,384``,
``MAX_JSON_DEPTH = 32``, strict ``CWE-22`` relative path containment, explicit
rejection of symlink/junction metadata, and lexicographic canonical key/asset
ordering.
"""

from __future__ import annotations

from bisect import bisect_left
from dataclasses import dataclass, field
from enum import Enum

from audio_project_bundle.budget import WorkBudget, resolve_work_budget
from audio_project_bundle.checksum import (
    Sha256Hasher,
    decode_hex_digest,
    encode_hex_lower,
    sha256_bytes_budgeted,
)
from audio_project_bundle.error import (
    MAX_ALLOC_BYTES,
    MAX_ASSET_BYTES,
    MAX_ASSETS,
    MAX_LABELS,
    MAX_MANIFEST_BYTES,
    MAX_TRACKS,
    SCHEMA_VERSION,
    U32_MAX,
    BundleError,
    validate_asset_id,
    validate_bytes_input,
    validate_int_no_bool,
    validate_project_name,
    validate_sample_rate,
    validate_sequence_bounds,
    validate_u64,
)
from audio_project_bundle.interchange import (
    AudacityLabel,
    EdlDocument,
    EdlFrameRate,
    format_audacity_labels,
    format_cmx3600_edl,
    parse_audacity_labels,
    parse_cmx3600_edl,
)
from audio_project_bundle.json_canon import (
    escape_json_str_bytes,
    parse_json_budgeted,
)
from audio_project_bundle.path_guard import (
    CanonicalRelPath,
    validate_non_symlink_metadata,
    validate_relative_path,
)

_ALLOWED_ASSET_KEYS: frozenset[str] = frozenset(
    {
        "asset_id",
        "binding_sha256",
        "byte_len",
        "content_sha256",
        "kind",
        "rel_path",
    }
)
_ALLOWED_MANIFEST_KEYS: frozenset[str] = frozenset(
    {
        "schema_version",
        "project_name",
        "sample_rate_hz",
        "frame_rate",
        "tracks_count",
        "assets",
        "labels",
        "edl",
    }
)


class AssetKind(Enum):
    """Allowed regular asset types inside a project bundle."""

    AUDIO_PCM = "audio_pcm"
    MIDI = "midi"
    AUTOMATION = "automation"
    LABEL_TRACK = "label_track"
    EDL = "edl"
    METADATA = "metadata"

    @classmethod
    def parse(cls, s: object) -> AssetKind:
        """Parse a validated asset kind string, rejecting symlink/device kinds."""
        if not isinstance(s, str):
            raise BundleError.invalid_input(
                "kind", f"expected str, got {type(s).__name__}"
            )
        validate_non_symlink_metadata(s, None, False)
        for member in cls:
            if member.value == s:
                return member
        raise BundleError.invalid_input(
            "kind", f"unsupported asset kind '{s}'"
        )

    def as_str(self) -> str:
        """Return canonical string representation."""
        return self.value


def compute_asset_binding_sha256(
    asset_id: str,
    rel_path: CanonicalRelPath,
    byte_len: int,
    content_sha256: bytes | bytearray | memoryview,
) -> bytes:
    """Compute the canonical domain-separated binding digest for an asset reference.

    ``SHA-256("AUD10-ASSET-BIND-v1\\0" || u32_be(id_len) || asset_id ||
    u32_be(path_len) || rel_path || u64_be(byte_len) || content_sha256)``.
    """
    validate_asset_id(asset_id)
    if not isinstance(rel_path, CanonicalRelPath):
        raise BundleError.invalid_input(
            "rel_path",
            f"expected CanonicalRelPath, got {type(rel_path).__name__}",
        )
    bl = validate_u64("byte_len", byte_len)
    if bl > MAX_ASSET_BYTES:
        raise BundleError.limit_exceeded("MAX_ASSET_BYTES", bl, MAX_ASSET_BYTES)
    digest_mv = validate_bytes_input(
        content_sha256, "content_sha256", 32, "MAX_ASSET_ID_BYTES"
    )
    if len(digest_mv) != 32:
        raise BundleError.invalid_input(
            "content_sha256",
            f"expected 32-byte digest, got {len(digest_mv)} bytes",
        )
    id_bytes = asset_id.encode("ascii")
    path_bytes = rel_path.as_str().encode("utf-8")

    h = Sha256Hasher()
    h.update(b"AUD10-ASSET-BIND-v1\0")
    h.update(len(id_bytes).to_bytes(4, "big"))
    h.update(id_bytes)
    h.update(len(path_bytes).to_bytes(4, "big"))
    h.update(path_bytes)
    h.update(bl.to_bytes(8, "big"))
    h.update(digest_mv)
    return h.finalize()


@dataclass(frozen=True, slots=True)
class AssetRef:
    """Content-addressed clip/asset reference."""

    asset_id: str
    kind: AssetKind
    rel_path: CanonicalRelPath
    byte_len: int
    content_sha256: bytes
    binding_sha256: bytes

    def __post_init__(self) -> None:
        validate_asset_id(self.asset_id)
        if not isinstance(self.kind, AssetKind):
            raise BundleError.invalid_input(
                "kind", f"expected AssetKind, got {type(self.kind).__name__}"
            )
        if not isinstance(self.rel_path, CanonicalRelPath):
            raise BundleError.invalid_input(
                "rel_path",
                f"expected CanonicalRelPath, got {type(self.rel_path).__name__}",
            )
        bl = validate_u64("byte_len", self.byte_len)
        if bl > MAX_ASSET_BYTES:
            raise BundleError.limit_exceeded(
                "MAX_ASSET_BYTES", bl, MAX_ASSET_BYTES
            )
        c_mv = validate_bytes_input(
            self.content_sha256, "content_sha256", 32, "MAX_ASSET_ID_BYTES"
        )
        if len(c_mv) != 32:
            raise BundleError.invalid_input(
                "content_sha256", "expected 32-byte digest"
            )
        b_mv = validate_bytes_input(
            self.binding_sha256, "binding_sha256", 32, "MAX_ASSET_ID_BYTES"
        )
        if len(b_mv) != 32:
            raise BundleError.invalid_input(
                "binding_sha256", "expected 32-byte digest"
            )
        c_bytes = bytes(c_mv)
        b_bytes = bytes(b_mv)
        object.__setattr__(self, "content_sha256", c_bytes)
        object.__setattr__(self, "binding_sha256", b_bytes)
        expected = compute_asset_binding_sha256(
            self.asset_id, self.rel_path, bl, c_bytes
        )
        if expected != b_bytes:
            raise BundleError.checksum_mismatch(0)

    @classmethod
    def create(
        cls,
        asset_id: str,
        kind: AssetKind,
        rel_path_raw: str,
        byte_len: int,
        content_sha256: bytes | bytearray | memoryview,
        budget: WorkBudget | None = None,
    ) -> AssetRef:
        """Construct and validate an :class:`AssetRef` from an explicit digest."""
        b = resolve_work_budget(budget)
        b.charge(1)
        validate_asset_id(asset_id)
        if not isinstance(kind, AssetKind):
            raise BundleError.invalid_input(
                "kind", f"expected AssetKind, got {type(kind).__name__}"
            )
        rel_path = validate_relative_path(rel_path_raw, b)
        binding_sha256 = compute_asset_binding_sha256(
            asset_id, rel_path, byte_len, content_sha256
        )
        b.charge_alloc(len(asset_id.encode("ascii")))
        return cls(
            asset_id=asset_id,
            kind=kind,
            rel_path=rel_path,
            byte_len=byte_len,
            content_sha256=bytes(content_sha256),
            binding_sha256=binding_sha256,
        )

    @classmethod
    def from_bytes(
        cls,
        asset_id: str,
        kind: AssetKind,
        rel_path_raw: str,
        data: bytes | bytearray | memoryview,
        budget: WorkBudget | None = None,
    ) -> AssetRef:
        """Construct a content-addressed :class:`AssetRef` by hashing ``data``."""
        b = resolve_work_budget(budget)
        mv = validate_bytes_input(
            data, "asset_bytes", MAX_ALLOC_BYTES, "MAX_ALLOC_BYTES"
        )
        byte_len = len(mv)
        if byte_len > MAX_ASSET_BYTES:
            raise BundleError.limit_exceeded(
                "MAX_ASSET_BYTES", byte_len, MAX_ASSET_BYTES
            )
        content_sha256 = sha256_bytes_budgeted(mv, b)
        return cls.create(
            asset_id=asset_id,
            kind=kind,
            rel_path_raw=rel_path_raw,
            byte_len=byte_len,
            content_sha256=content_sha256,
            budget=b,
        )

    def to_json_value(self) -> dict[str, object]:
        """Convert this :class:`AssetRef` into a canonical JSON object dict."""
        return {
            "asset_id": self.asset_id,
            "binding_sha256": encode_hex_lower(self.binding_sha256),
            "byte_len": self.byte_len,
            "content_sha256": encode_hex_lower(self.content_sha256),
            "kind": self.kind.as_str(),
            "rel_path": self.rel_path.as_str(),
        }

    def validate_integrity(self) -> None:
        """Re-verify ``asset_id``, ``byte_len``, and ``binding_sha256``."""
        expected = compute_asset_binding_sha256(
            self.asset_id, self.rel_path, self.byte_len, self.content_sha256
        )
        if expected != self.binding_sha256:
            raise BundleError.checksum_mismatch(0)

    @classmethod
    def from_json_value(
        cls, val: object, budget: WorkBudget | None = None
    ) -> AssetRef:
        """Parse and strictly validate an :class:`AssetRef` from a JSON dict."""
        b = resolve_work_budget(budget)
        if not isinstance(val, dict):
            raise BundleError.invalid_input(
                "asset", "asset entry must be a JSON object"
            )
        if "is_symlink" in val or "symlink_target" in val:
            raise BundleError.path_violation(
                "symlink/junction metadata is forbidden in project bundle"
            )
        kind_raw = val.get("kind")
        if isinstance(kind_raw, str):
            validate_non_symlink_metadata(kind_raw, None, False)

        for key in val:
            if key not in _ALLOWED_ASSET_KEYS:
                raise BundleError.invalid_input(
                    "asset", f"unknown asset field '{key}'"
                )

        asset_id = val.get("asset_id")
        if not isinstance(asset_id, str):
            raise BundleError.invalid_input(
                "asset_id", "missing string field"
            )
        kind = AssetKind.parse(kind_raw)
        rel_path = val.get("rel_path")
        if not isinstance(rel_path, str):
            raise BundleError.invalid_input(
                "rel_path", "missing string field"
            )
        byte_len = val.get("byte_len")
        if isinstance(byte_len, bool) or not isinstance(byte_len, int) or byte_len < 0:
            raise BundleError.invalid_input(
                "byte_len", "missing unsigned integer field"
            )
        content_hex = val.get("content_sha256")
        if not isinstance(content_hex, str):
            raise BundleError.invalid_input(
                "content_sha256", "missing 64-hex string field"
            )
        content_sha256 = decode_hex_digest(content_hex)
        binding_hex = val.get("binding_sha256")
        if not isinstance(binding_hex, str):
            raise BundleError.invalid_input(
                "binding_sha256", "missing 64-hex binding_sha256 field"
            )
        claimed_binding = decode_hex_digest(binding_hex)

        asset = cls.create(
            asset_id=asset_id,
            kind=kind,
            rel_path_raw=rel_path,
            byte_len=byte_len,
            content_sha256=content_sha256,
            budget=b,
        )
        if claimed_binding != asset.binding_sha256:
            raise BundleError.checksum_mismatch(0)
        return asset


def verify_asset_bytes(
    asset: AssetRef,
    data: bytes | bytearray | memoryview,
    budget: WorkBudget | None = None,
) -> None:
    """Verify in-memory clip ``data`` against an :class:`AssetRef`."""
    b = resolve_work_budget(budget)
    b.charge(1)
    if not isinstance(asset, AssetRef):
        raise BundleError.invalid_input(
            "asset", f"expected AssetRef, got {type(asset).__name__}"
        )
    mv = validate_bytes_input(
        data, "asset_bytes", MAX_ALLOC_BYTES, "MAX_ALLOC_BYTES"
    )
    if len(mv) != asset.byte_len:
        raise BundleError.checksum_mismatch(0)
    asset.validate_integrity()
    actual_digest = sha256_bytes_budgeted(mv, b)
    if actual_digest != asset.content_sha256:
        raise BundleError.checksum_mismatch(0)


def _append_json_chunk(
    out: bytearray, chunk: bytes, budget: WorkBudget
) -> None:
    next_len = len(out) + len(chunk)
    if next_len > MAX_MANIFEST_BYTES:
        raise BundleError.limit_exceeded(
            "MAX_MANIFEST_BYTES", next_len, MAX_MANIFEST_BYTES
        )
    budget.charge_alloc(len(chunk))
    out.extend(chunk)


@dataclass(slots=True)
class ProjectManifest:
    """Canonical audio project bundle manifest (``aud10-project-bundle-v1``)."""

    project_name: str
    sample_rate_hz: int
    frame_rate: EdlFrameRate
    tracks_count: int
    schema_version: str = SCHEMA_VERSION
    assets: list[AssetRef] = field(default_factory=list)
    labels: list[AudacityLabel] = field(default_factory=list)
    edl: EdlDocument | None = None

    def __post_init__(self) -> None:
        if (
            not isinstance(self.schema_version, str)
            or self.schema_version != SCHEMA_VERSION
        ):
            raise BundleError.invalid_input(
                "schema_version", f"expected '{SCHEMA_VERSION}'"
            )
        validate_project_name(self.project_name)
        validate_sample_rate(self.sample_rate_hz)
        if not isinstance(self.frame_rate, EdlFrameRate):
            raise BundleError.invalid_input(
                "frame_rate",
                f"expected EdlFrameRate, got {type(self.frame_rate).__name__}",
            )
        tc = validate_int_no_bool("tracks_count", self.tracks_count)
        if tc < 0:
            raise BundleError.invalid_input("tracks_count", "must be >= 0")
        if tc > MAX_TRACKS:
            raise BundleError.limit_exceeded("MAX_TRACKS", tc, MAX_TRACKS)
        assets_seq = validate_sequence_bounds(
            self.assets, "MAX_ASSETS", MAX_ASSETS
        )
        norm_assets: list[AssetRef] = []
        seen_ids: set[str] = set()
        seen_paths: set[str] = set()
        for idx, item in enumerate(assets_seq):
            if not isinstance(item, AssetRef):
                raise BundleError.invalid_input(
                    f"assets[{idx}]",
                    f"expected AssetRef, got {type(item).__name__}",
                )
            item.validate_integrity()
            if item.asset_id in seen_ids:
                raise BundleError.duplicate_key(item.asset_id)
            if item.rel_path.as_str() in seen_paths:
                raise BundleError.duplicate_key(item.rel_path.as_str())
            seen_ids.add(item.asset_id)
            seen_paths.add(item.rel_path.as_str())
            norm_assets.append(item)
        norm_assets.sort(key=lambda a: a.asset_id)
        self.assets = norm_assets

        labels_seq = validate_sequence_bounds(
            self.labels, "MAX_LABELS", MAX_LABELS
        )
        norm_labels: list[AudacityLabel] = []
        prev_start = 0.0
        for idx, lbl in enumerate(labels_seq):
            if not isinstance(lbl, AudacityLabel):
                raise BundleError.invalid_input(
                    f"labels[{idx}]",
                    f"expected AudacityLabel, got {type(lbl).__name__}",
                )
            if lbl.start_sec < prev_start:
                raise BundleError.malformed_exchange(
                    idx + 1, "label start_sec must be non-decreasing"
                )
            prev_start = lbl.start_sec
            norm_labels.append(lbl)
        self.labels = norm_labels

        if self.edl is not None and not isinstance(self.edl, EdlDocument):
            raise BundleError.invalid_input(
                "edl", f"expected EdlDocument or None, got {type(self.edl).__name__}"
            )

    @classmethod
    def new(
        cls,
        project_name: str,
        sample_rate_hz: int,
        frame_rate: EdlFrameRate,
        tracks_count: int,
    ) -> ProjectManifest:
        """Create a validated empty :class:`ProjectManifest`."""
        return cls(
            project_name=project_name,
            sample_rate_hz=sample_rate_hz,
            frame_rate=frame_rate,
            tracks_count=tracks_count,
        )

    def add_asset(
        self, asset: AssetRef, budget: WorkBudget | None = None
    ) -> None:
        """Add a content-addressed :class:`AssetRef` sorted by ``asset_id``."""
        b = resolve_work_budget(budget)
        b.charge(1)
        if not isinstance(asset, AssetRef):
            raise BundleError.invalid_input(
                "asset", f"expected AssetRef, got {type(asset).__name__}"
            )
        asset.validate_integrity()
        if len(self.assets) >= MAX_ASSETS:
            raise BundleError.limit_exceeded(
                "MAX_ASSETS", len(self.assets) + 1, MAX_ASSETS
            )
        alloc_cost = (
            128
            + len(asset.asset_id.encode("ascii"))
            + len(asset.rel_path.as_str().encode("utf-8"))
        )
        b.charge_both(max(1, len(self.assets)), alloc_cost)
        for existing in self.assets:
            if existing.asset_id == asset.asset_id:
                raise BundleError.duplicate_key(asset.asset_id)
            if existing.rel_path == asset.rel_path:
                raise BundleError.duplicate_key(asset.rel_path.as_str())
        keys = [a.asset_id for a in self.assets]
        pos = bisect_left(keys, asset.asset_id)
        self.assets.insert(pos, asset)

    def remove_asset(
        self, asset_id: str, budget: WorkBudget | None = None
    ) -> AssetRef:
        """Remove an asset by ``asset_id``."""
        b = resolve_work_budget(budget)
        b.charge(1)
        if not isinstance(asset_id, str):
            raise BundleError.invalid_input(
                "asset_id", f"expected str, got {type(asset_id).__name__}"
            )
        keys = [a.asset_id for a in self.assets]
        idx = bisect_left(keys, asset_id)
        if idx >= len(self.assets) or self.assets[idx].asset_id != asset_id:
            raise BundleError.invalid_input(
                "asset_id", f"asset '{asset_id}' not found"
            )
        shift_work = max(1, len(self.assets) - idx)
        b.charge(shift_work)
        return self.assets.pop(idx)

    def get_asset(self, asset_id: str) -> AssetRef | None:
        """Look up an asset by ``asset_id`` in ``O(log N)``."""
        if not isinstance(asset_id, str):
            raise BundleError.invalid_input(
                "asset_id", f"expected str, got {type(asset_id).__name__}"
            )
        keys = [a.asset_id for a in self.assets]
        idx = bisect_left(keys, asset_id)
        if idx < len(self.assets) and self.assets[idx].asset_id == asset_id:
            return self.assets[idx]
        return None

    def to_canonical_json_bytes(
        self, budget: WorkBudget | None = None
    ) -> bytes:
        """Serialize into canonical compact deterministic UTF-8 JSON bytes."""
        b = resolve_work_budget(budget)
        b.charge(1)
        if self.schema_version != SCHEMA_VERSION:
            raise BundleError.invalid_input(
                "schema_version", f"expected '{SCHEMA_VERSION}'"
            )
        validate_project_name(self.project_name)
        validate_sample_rate(self.sample_rate_hz)
        if not isinstance(self.frame_rate, EdlFrameRate):
            raise BundleError.invalid_input(
                "frame_rate",
                f"expected EdlFrameRate, got {type(self.frame_rate).__name__}",
            )
        tc = validate_int_no_bool("tracks_count", self.tracks_count)
        if tc < 0:
            raise BundleError.invalid_input("tracks_count", "must be >= 0")
        if tc > MAX_TRACKS:
            raise BundleError.limit_exceeded("MAX_TRACKS", tc, MAX_TRACKS)
        assets_seq = validate_sequence_bounds(
            self.assets, "MAX_ASSETS", MAX_ASSETS
        )
        for idx, a in enumerate(assets_seq):
            if not isinstance(a, AssetRef):
                raise BundleError.invalid_input(
                    f"assets[{idx}]",
                    f"expected AssetRef, got {type(a).__name__}",
                )
        labels_seq = validate_sequence_bounds(
            self.labels, "MAX_LABELS", MAX_LABELS
        )
        if self.edl is not None and not isinstance(self.edl, EdlDocument):
            raise BundleError.invalid_input(
                "edl",
                f"expected EdlDocument or None, got {type(self.edl).__name__}",
            )

        refs_alloc = len(assets_seq) * 8
        sort_work = max(1, len(assets_seq)) * 2
        b.charge_both(sort_work, refs_alloc)

        sorted_refs = sorted(assets_seq, key=lambda a: a.asset_id)
        seen_ids: set[str] = set()
        seen_paths: set[str] = set()
        for a in sorted_refs:
            b.charge(1)
            a.validate_integrity()
            if a.asset_id in seen_ids:
                raise BundleError.duplicate_key(a.asset_id)
            if a.rel_path.as_str() in seen_paths:
                raise BundleError.duplicate_key(a.rel_path.as_str())
            seen_ids.add(a.asset_id)
            seen_paths.add(a.rel_path.as_str())

        edl_str = (
            format_cmx3600_edl(self.edl, b) if self.edl is not None else None
        )
        labels_str = (
            format_audacity_labels(labels_seq, b) if labels_seq else None
        )

        out = bytearray()
        _append_json_chunk(out, b'{"assets":[', b)
        for idx, a in enumerate(sorted_refs):
            b.charge(1)
            if idx > 0:
                _append_json_chunk(out, b",", b)
            _append_json_chunk(out, b'{"asset_id":', b)
            _append_json_chunk(out, escape_json_str_bytes(a.asset_id, b), b)
            _append_json_chunk(out, b',"binding_sha256":"', b)
            _append_json_chunk(
                out, encode_hex_lower(a.binding_sha256).encode("ascii"), b
            )
            _append_json_chunk(out, b'","byte_len":', b)
            _append_json_chunk(out, str(a.byte_len).encode("ascii"), b)
            _append_json_chunk(out, b',"content_sha256":"', b)
            _append_json_chunk(
                out, encode_hex_lower(a.content_sha256).encode("ascii"), b
            )
            _append_json_chunk(out, b'","kind":"', b)
            _append_json_chunk(out, a.kind.as_str().encode("ascii"), b)
            _append_json_chunk(out, b'","rel_path":', b)
            _append_json_chunk(
                out, escape_json_str_bytes(a.rel_path.as_str(), b), b
            )
            _append_json_chunk(out, b"}", b)
        _append_json_chunk(out, b"]", b)

        if edl_str is not None:
            _append_json_chunk(out, b',"edl":', b)
            _append_json_chunk(out, escape_json_str_bytes(edl_str, b), b)
        _append_json_chunk(out, b',"frame_rate":"', b)
        _append_json_chunk(out, self.frame_rate.as_str().encode("ascii"), b)
        _append_json_chunk(out, b'"', b)
        if labels_str is not None:
            _append_json_chunk(out, b',"labels":', b)
            _append_json_chunk(out, escape_json_str_bytes(labels_str, b), b)
        _append_json_chunk(out, b',"project_name":', b)
        _append_json_chunk(
            out, escape_json_str_bytes(self.project_name, b), b
        )
        _append_json_chunk(out, b',"sample_rate_hz":', b)
        _append_json_chunk(out, str(self.sample_rate_hz).encode("ascii"), b)
        _append_json_chunk(out, b',"schema_version":', b)
        _append_json_chunk(
            out, escape_json_str_bytes(self.schema_version, b), b
        )
        _append_json_chunk(out, b',"tracks_count":', b)
        _append_json_chunk(out, str(self.tracks_count).encode("ascii"), b)
        _append_json_chunk(out, b"}", b)
        return bytes(out)

    def manifest_sha256(self, budget: WorkBudget | None = None) -> bytes:
        """Compute FIPS 180-4 SHA-256 digest of :meth:`to_canonical_json_bytes`."""
        b = resolve_work_budget(budget)
        raw = self.to_canonical_json_bytes(b)
        return sha256_bytes_budgeted(raw, b)

    @classmethod
    def from_json_bytes(
        cls,
        data: bytes | bytearray | memoryview,
        budget: WorkBudget | None = None,
    ) -> ProjectManifest:
        """Parse and strictly validate a :class:`ProjectManifest` from JSON."""
        b = resolve_work_budget(budget)
        val = parse_json_budgeted(data, b)
        if not isinstance(val, dict):
            raise BundleError.invalid_input(
                "manifest", "root JSON value must be an object"
            )
        if "is_symlink" in val or "symlink_target" in val:
            raise BundleError.path_violation(
                "symlink/junction metadata is forbidden in project manifest"
            )
        for key in val:
            if key not in _ALLOWED_MANIFEST_KEYS:
                raise BundleError.invalid_input(
                    "manifest", f"unknown manifest key '{key}'"
                )

        schema_version = val.get("schema_version")
        if not isinstance(schema_version, str):
            raise BundleError.invalid_input(
                "schema_version", "missing string field"
            )
        if schema_version != SCHEMA_VERSION:
            raise BundleError.invalid_input(
                "schema_version",
                f"expected '{SCHEMA_VERSION}', got '{schema_version}'",
            )

        project_name = val.get("project_name")
        if not isinstance(project_name, str):
            raise BundleError.invalid_input(
                "project_name", "missing string field"
            )

        sr_raw = val.get("sample_rate_hz")
        if (
            isinstance(sr_raw, bool)
            or not isinstance(sr_raw, int)
            or sr_raw < 0
        ):
            raise BundleError.invalid_input(
                "sample_rate_hz", "missing integer field"
            )
        if sr_raw > U32_MAX:
            raise BundleError.invalid_input(
                "sample_rate_hz", "sample_rate_hz out of u32 bounds"
            )

        if "frame_rate" not in val:
            frame_rate_str: object = "30"
        else:
            frame_rate_str = val["frame_rate"]
            if not isinstance(frame_rate_str, str):
                raise BundleError.invalid_input(
                    "frame_rate", "frame_rate must be a string"
                )
        frame_rate = EdlFrameRate.parse_label(frame_rate_str)

        tracks_raw = val.get("tracks_count")
        if (
            isinstance(tracks_raw, bool)
            or not isinstance(tracks_raw, int)
            or tracks_raw < 0
        ):
            raise BundleError.invalid_input(
                "tracks_count", "missing integer field"
            )
        if tracks_raw > MAX_TRACKS:
            raise BundleError.limit_exceeded(
                "MAX_TRACKS", tracks_raw, MAX_TRACKS
            )

        manifest = cls.new(project_name, sr_raw, frame_rate, tracks_raw)

        assets_arr = val.get("assets")
        if not isinstance(assets_arr, list):
            raise BundleError.invalid_input("assets", "missing array field")
        if len(assets_arr) > MAX_ASSETS:
            raise BundleError.limit_exceeded(
                "MAX_ASSETS", len(assets_arr), MAX_ASSETS
            )
        b.charge_alloc(len(assets_arr) * 128)

        seen_ids: set[str] = set()
        seen_paths: set[str] = set()
        parsed_assets: list[AssetRef] = []
        for item in assets_arr:
            asset = AssetRef.from_json_value(item, b)
            if asset.asset_id in seen_ids:
                raise BundleError.duplicate_key(asset.asset_id)
            if asset.rel_path.as_str() in seen_paths:
                raise BundleError.duplicate_key(asset.rel_path.as_str())
            seen_ids.add(asset.asset_id)
            seen_paths.add(asset.rel_path.as_str())
            parsed_assets.append(asset)
        parsed_assets.sort(key=lambda a: a.asset_id)
        manifest.assets = parsed_assets

        if "labels" in val:
            labels_val = val["labels"]
            if not isinstance(labels_val, str):
                raise BundleError.invalid_input(
                    "labels",
                    "labels must be an Audacity label track string",
                )
            manifest.labels = parse_audacity_labels(labels_val, b)

        if "edl" in val:
            edl_val = val["edl"]
            if not isinstance(edl_val, str):
                raise BundleError.invalid_input(
                    "edl", "edl must be a CMX 3600 EDL string"
                )
            manifest.edl = parse_cmx3600_edl(edl_val, frame_rate, b)

        return manifest
