"""encoder_torch.py -- the real backend of arm E: ModernBERT-base on torch, CPU only (19.13).

The only file that imports torch, transformers, tokenizers or safetensors. It is loaded at
the program boundary (``encoder_arm.torch_backend``, ``e1_arms``), so every rule in
``encoder_arm.py`` can be tested with a fake and without these libraries, which are approved
for the cloud environment only.

The tagger::

    ids --ModernBERT encoder--> hidden (768) --prediction-head transform (dense, GELU, norm,
    pretrained)--> --new linear layer (seeded by the run's seed)--> logits for O, B, I

The network is switched off by the caller, in the shell, before Python starts
(``HF_HUB_OFFLINE=1 TRANSFORMERS_OFFLINE=1``); the backend refuses to load without both.
``OMP_WAIT_POLICY=PASSIVE`` is worth setting there too: 8 threads on fewer cores must not spin.

Weights come from the local, digest-checked directory,
``trust_remote_code=False`` and safetensors only. Nothing is ever unpickled: checkpoints and
the training state are safetensors.
"""

from __future__ import annotations

import os
import platform
from importlib import metadata
from pathlib import Path

import e1_freeze as FZ

VERSIONS = {"torch": "2.12.0", "transformers": "5.10.2", "tokenizers": "0.22.2", "safetensors": "0.7.0", "numpy": "2.5.5"}
PYTHON = ("3", "12")            # 19.21: one interpreter runs every arm
THREADS = 8
ENCODER_PARAMS, TAGGER_PARAMS = 149_014_272, 149_607_171
CLASS_WEIGHTS = (1.0, 3.0, 3.0)                          # O, B, I
BETAS, EPS, WEIGHT_DECAY, CLIP = (0.9, 0.999), 1e-8, 0.01, 1.0


class TorchBackend:
    def __init__(self, model_dir: Path, seed: int):
        for name, want in VERSIONS.items():
            try:
                got = metadata.version(name).split("+")[0]  # torch's CPU wheel reports "2.12.0+cpu"
            except metadata.PackageNotFoundError:
                raise FZ.Refused(f"{name} is not installed; 19.13/19.21 pin {want} (the rented machine only)") from None
            FZ.need(got == want, f"{name} {got} is installed; 19.13/19.21 pin {want}")
        FZ.need(platform.python_version_tuple()[:2] == PYTHON, "19.21 pins Python 3.12")
        FZ.need(all(os.environ.get(k) == "1" for k in ("HF_HUB_OFFLINE", "TRANSFORMERS_OFFLINE")),
                "set HF_HUB_OFFLINE=1 and TRANSFORMERS_OFFLINE=1: weights are loaded with the network off (19.13)")

        import safetensors.torch
        import tokenizers
        import torch
        import transformers

        self.torch, self.st = torch, safetensors.torch
        if torch.get_num_interop_threads() != 1:
            torch.set_num_interop_threads(1)             # allowed only once per process
        torch.set_num_threads(THREADS)
        torch.use_deterministic_algorithms(True)
        torch.manual_seed(seed)

        mlm, info = transformers.AutoModelForMaskedLM.from_pretrained(
            str(model_dir), local_files_only=True, trust_remote_code=False, use_safetensors=True,
            attn_implementation="sdpa", dtype=torch.float32, output_loading_info=True)
        FZ.need(not info["missing_keys"] and not info["mismatched_keys"], "the pretrained weights did not load completely")
        torch.manual_seed(seed)                          # the new layer depends on the seed alone
        out = torch.nn.Linear(mlm.config.hidden_size, 3)
        self.net = torch.nn.ModuleDict({"encoder": mlm.model, "transform": mlm.head, "out": out})
        self.net.requires_grad_(True)
        count = sum(p.numel() for p in mlm.model.parameters())
        FZ.need((count, self.param_count()) == (ENCODER_PARAMS, TAGGER_PARAMS),
                f"parameter counts {count}, {self.param_count()} differ from 19.13")
        self.pad = mlm.config.pad_token_id
        self.tok = tokenizers.Tokenizer.from_file(str(Path(model_dir) / "tokenizer.json"))
        self.tok.no_truncation()
        self.tok.no_padding()
        self.opt = torch.optim.AdamW(self.net.parameters(), lr=0.0, betas=BETAS, eps=EPS, weight_decay=WEIGHT_DECAY,
                                     foreach=False)
        self.steps = 0

    def encode(self, text: str):
        e = self.tok.encode(text)                        # offsets are in characters
        return list(e.ids), [tuple(o) for o in e.offsets], [bool(x) for x in e.special_tokens_mask]

    def _logits(self, ids, mask):
        hidden = self.net["encoder"](input_ids=ids, attention_mask=mask).last_hidden_state
        return self.net["out"](self.net["transform"](hidden))

    def probabilities(self, ids: list[int]) -> list[float]:
        t = self.torch
        self.net.eval()
        with t.no_grad():
            x = t.tensor([ids], dtype=t.long)
            p = t.softmax(self._logits(x, t.ones_like(x))[0].double(), -1)
        return (p[:, 1] + p[:, 2]).tolist()

    def train_step(self, batch_ids, batch_labels, lr: float) -> float:
        t = self.torch
        width = max(len(x) for x in batch_ids)
        ids = t.tensor([x + [self.pad] * (width - len(x)) for x in batch_ids], dtype=t.long)
        mask = t.tensor([[1] * len(x) + [0] * (width - len(x)) for x in batch_ids], dtype=t.long)
        y = t.tensor([x + [-1] * (width - len(x)) for x in batch_labels], dtype=t.long)
        self.net.train()
        for g in self.opt.param_groups:
            g["lr"] = lr
        self.opt.zero_grad(set_to_none=True)
        logits = self._logits(ids, mask)
        ce = t.nn.functional.cross_entropy(logits.view(-1, 3), y.view(-1), ignore_index=-1, reduction="none")
        weight = t.tensor(CLASS_WEIGHTS)[y.view(-1).clamp(min=0)] * (y.view(-1) >= 0)
        loss = (ce * weight).sum() / weight.sum().clamp(min=1.0)    # divided by the sum of weights
        loss.backward()
        t.nn.utils.clip_grad_norm_(self.net.parameters(), CLIP, error_if_nonfinite=True)
        self.opt.step()
        self.steps += 1
        return float(loss.detach())

    def _write(self, tensors: dict, path: Path, meta: dict | None = None) -> None:
        tmp = Path(str(path) + ".tmp")
        self.st.save_file(tensors, str(tmp), metadata=meta)
        os.chmod(tmp, 0o600)
        os.replace(tmp, path)

    def _weights(self) -> dict:
        return {k: v.detach().contiguous() for k, v in self.net.state_dict().items()}

    def save_weights(self, path: Path) -> None:
        self._write(self._weights(), path)

    def load_weights(self, path: Path) -> None:
        self.net.load_state_dict(self.st.load_file(str(path)), strict=True)

    def save_state(self, path: Path) -> None:
        tensors = {f"w:{k}": v for k, v in self._weights().items()}
        for name, p in self.net.named_parameters():
            s = self.opt.state.get(p)
            if s:
                tensors[f"m:{name}"], tensors[f"v:{name}"] = s["exp_avg"], s["exp_avg_sq"]
        self._write(tensors, path, {"steps": str(self.steps)})

    def load_state(self, path: Path) -> None:
        import safetensors

        with safetensors.safe_open(str(path), framework="pt") as fh:
            self.steps = int(fh.metadata()["steps"])
        tensors = self.st.load_file(str(path))
        self.net.load_state_dict({k[2:]: v for k, v in tensors.items() if k.startswith("w:")}, strict=True)
        for name, p in self.net.named_parameters():
            if f"m:{name}" in tensors:
                self.opt.state[p] = {"step": self.torch.tensor(float(self.steps)), "exp_avg": tensors[f"m:{name}"].clone(),
                                     "exp_avg_sq": tensors[f"v:{name}"].clone()}

    def param_count(self) -> int:
        return sum(p.numel() for p in self.net.parameters())

    def environment(self) -> dict:
        cpu = ""
        if os.path.exists("/proc/cpuinfo"):
            with open("/proc/cpuinfo", encoding="utf-8", errors="replace") as fh:
                cpu = next((x.split(":", 1)[1].strip() for x in fh if x.startswith("model name")), "")
        return dict({n: metadata.version(n) for n in VERSIONS}, python=platform.python_version(),
                    platform=platform.platform(), cpu_model=cpu, cpus=os.cpu_count(), threads=THREADS)
