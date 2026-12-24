"""Unified composable ``RestorationChain`` (``AUD03``)."""

from __future__ import annotations

from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass

from audio_restoration.dc_remover import DcRemover, DcRemoverConfig
from audio_restoration.declicker import DeClicker, DeClickerConfig
from audio_restoration.declipper import DeClipper, DeClipperConfig
from audio_restoration.deesser import DeEsser, DeEsserConfig
from audio_restoration.dehummer import DeHummer, DeHummerConfig
from audio_restoration.denoiser import SpectralDenoiser
from audio_restoration.error import (
    MAX_CHAIN_STAGES,
    MAX_WORK_BUDGET,
    RestorationError,
    WorkBudget,
    flush_denormal_unchecked,
    validate_channels,
    validate_int_no_bool,
    validate_mutable_audio_block_with_budget,
    validate_sample_rate,
    validate_sequence_bounds,
    write_back_inplace,
)


@dataclass(frozen=True, slots=True)
class RestorationStage:
    """One configured stage inside ``RestorationChain``."""

    kind: str
    processor: object


class RestorationChain:
    """Composable, transactional multi-channel audio restoration pipeline."""

    __slots__ = ("_sample_rate_hz", "_channels", "_stages")

    def __init__(self, sample_rate_hz: float, channels: int) -> None:
        self._sample_rate_hz = validate_sample_rate(sample_rate_hz)
        self._channels = validate_channels(channels)
        self._stages: list[RestorationStage] = []

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def stage_count(self) -> int:
        """Number of configured stages (``0..=MAX_CHAIN_STAGES``)."""
        return len(self._stages)

    def _check_stage_capacity(self) -> None:
        if len(self._stages) >= MAX_CHAIN_STAGES:
            raise RestorationError.limit_exceeded(
                "MAX_CHAIN_STAGES", len(self._stages) + 1, MAX_CHAIN_STAGES
            )

    def add_dc_remover(self, config: DcRemoverConfig | None = None) -> None:
        """Append a ``DcRemover`` stage (atomic on error)."""
        self._check_stage_capacity()
        proc = DcRemover(self._channels, config)
        self._stages.append(RestorationStage("DcRemove", proc))

    def add_de_hummer(self, config: DeHummerConfig | None = None) -> None:
        """Append a ``DeHummer`` stage (atomic on error)."""
        self._check_stage_capacity()
        proc = DeHummer(self._sample_rate_hz, self._channels, config)
        self._stages.append(RestorationStage("DeHum", proc))

    def add_de_clicker(self, config: DeClickerConfig | None = None) -> None:
        """Append a ``DeClicker`` stage (atomic on error)."""
        self._check_stage_capacity()
        proc = DeClicker(config)
        self._stages.append(
            RestorationStage("DeClick", [proc.clone() for _ in range(self._channels)])
        )

    def add_de_clipper(self, config: DeClipperConfig | None = None) -> None:
        """Append a ``DeClipper`` stage (atomic on error)."""
        self._check_stage_capacity()
        proc = DeClipper(config)
        self._stages.append(
            RestorationStage("DeClip", [proc.clone() for _ in range(self._channels)])
        )

    def add_de_esser(self, config: DeEsserConfig | None = None) -> None:
        """Append a ``DeEsser`` stage (atomic on error)."""
        self._check_stage_capacity()
        proc = DeEsser(self._sample_rate_hz, self._channels, config)
        self._stages.append(RestorationStage("DeEss", proc))

    def add_spectral_denoiser(self, denoiser: SpectralDenoiser) -> None:
        """Append a pre-profiled ``SpectralDenoiser`` stage (atomic on error)."""
        self._check_stage_capacity()
        if not isinstance(denoiser, SpectralDenoiser):
            raise RestorationError.invalid_parameter(
                "denoiser", "must be a SpectralDenoiser"
            )
        if not denoiser.has_noise_profile():
            raise RestorationError.missing_noise_profile()
        if abs(denoiser.config().sample_rate_hz - self._sample_rate_hz) > 1.0e-6:
            raise RestorationError.shape_mismatch(
                f"denoiser sample rate {denoiser.config().sample_rate_hz} Hz "
                f"does not match chain {self._sample_rate_hz} Hz"
            )
        per_ch = []
        for _ in range(self._channels):
            copy = denoiser.clone()
            copy.reset_temporal_state()
            per_ch.append(copy)
        self._stages.append(RestorationStage("Denoise", per_ch))

    def reset(self) -> None:
        """Reset temporal/filter state across all stages (retaining noise profiles)."""
        for st in self._stages:
            if st.kind in ("DcRemove", "DeHum", "DeEss"):
                st.processor.reset()  # type: ignore[attr-defined]
            elif st.kind == "Denoise":
                for d in st.processor:  # type: ignore[attr-defined]
                    d.reset_temporal_state()

    def _clone_stages(self) -> list[RestorationStage]:
        cloned: list[RestorationStage] = []
        for st in self._stages:
            if isinstance(st.processor, list):
                cloned.append(
                    RestorationStage(
                        st.kind, [p.clone() for p in st.processor]
                    )
                )
            else:
                cloned.append(
                    RestorationStage(
                        st.kind, st.processor.clone()  # type: ignore[attr-defined]
                    )
                )
        return cloned

    def process(self, channels: Sequence[Sequence[float]]) -> list[list[float]]:
        """Process a multi-channel block returning newly allocated buffers."""
        if isinstance(channels, (str, bytes, bytearray, memoryview)) or not isinstance(
            channels, Sequence
        ):
            raise RestorationError.shape_mismatch("channels must be a sequence")
        if len(channels) != self._channels:
            raise RestorationError.shape_mismatch(
                f"expected {self._channels} channels, got {len(channels)}"
            )
        staged: list[list[float]] = []
        for idx, ch in enumerate(channels):
            seq = validate_sequence_bounds(ch, f"channels[{idx}]")
            staged.append(list(seq))
        self.process_block(staged)
        return staged

    def process_block(self, channels: Sequence[MutableSequence[float]]) -> None:
        """Process a multi-channel block in-place atomically under default budget."""
        self.process_block_with_budget(channels, MAX_WORK_BUDGET)

    def process_block_with_budget(
        self,
        channels: Sequence[MutableSequence[float]],
        budget_limit: int,
    ) -> None:
        """Process a multi-channel block in-place under an explicit ``WorkBudget``."""
        lim = validate_int_no_bool("budget_limit", budget_limit)
        if lim < 0:
            raise RestorationError.invalid_parameter(
                "budget_limit", "must be non-negative"
            )
        budget = WorkBudget(lim)
        frames = validate_mutable_audio_block_with_budget(
            self._channels, channels, budget
        )
        budget.charge(self._channels * frames)

        staged_stages = self._clone_stages()
        staged_bufs = [
            [flush_denormal_unchecked(float(x)) for x in ch] for ch in channels
        ]

        for st in staged_stages:
            for ch_idx, buf in enumerate(staged_bufs):
                budget.charge(1)
                if st.kind in ("DcRemove", "DeHum", "DeEss"):
                    st.processor.process_channel_with_budget(  # type: ignore[attr-defined]
                        ch_idx, buf, budget
                    )
                else:
                    st.processor[ch_idx].process_with_budget(  # type: ignore[index]
                        buf, budget
                    )

        backups = [list(channels[c]) for c in range(self._channels)]
        written_ch = 0
        try:
            for ch_idx, buf in enumerate(staged_bufs):
                write_back_inplace(channels[ch_idx], buf)
                written_ch = ch_idx + 1
        except RestorationError:
            for c in range(written_ch):
                for i, val in enumerate(backups[c]):
                    channels[c][i] = val
            raise
        self._stages = staged_stages
