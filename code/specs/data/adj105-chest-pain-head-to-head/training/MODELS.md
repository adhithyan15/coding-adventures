# ADJ105 phase 1 -- local models

Only open-weights models under permissive licences (Apache-2.0 or MIT) touch
the training set.  No Claude or other cloud model generated, labelled or
paraphrased any training example.  Weights are **not** committed.

| | Teacher A | Teacher B |
|---|---|---|
| Family | Qwen3 (Alibaba) | Phi-4-mini (Microsoft) |
| Model | Qwen3-8B, Q4_K_M | Phi-4-mini-instruct (3.8B), Q4_K_M |
| Repo | `Qwen/Qwen3-8B-GGUF` | `unsloth/Phi-4-mini-instruct-GGUF` |
| Revision (commit) | `7c41481f57cb95916b40956ab2f0b139b296d974` | `78eb92a46fc37e6b524df991ed9aca9bc6aa7b80` |
| File | `Qwen3-8B-Q4_K_M.gguf` | `Phi-4-mini-instruct-Q4_K_M.gguf` |
| sha256 | `d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785` | `88c00229914083cd112853aab84ed51b87bdf6b9ce42f532d8c85c7c63b1730a` |
| Size | 5,027,783,488 B (4.68 GiB) | 2,491,874,272 B (2.32 GiB) |
| Licence (model card) | Apache-2.0 (`license: apache-2.0`, checked via the Hugging Face API) | MIT (`license: mit`, checked via the Hugging Face API) |
| Role | paraphraser of synthetic notes; extraction teacher on real reports | independent checker of paraphrases; extraction teacher on real reports |

Both sha256 values were computed locally after download and compared with the
LFS object id the Hugging Face tree API reports for that exact revision: they
match.  Two files total 7.5 GB, under the 10 GB budget; no other quantisation
was downloaded.

Provenance caveat on teacher B: the GGUF is a third-party conversion
(`unsloth`) of Microsoft's `Phi-4-mini-instruct`; its model card declares MIT,
inherited from the upstream release.  OLMo 2 (fully open training data) was not
used: free disk (4.8 GB left after the two models) did not allow a third model
and a 7B OLMo is slower than Qwen3-8B on this CPU.

## Runtime

* `llama-cpp-python==0.3.16` (sdist sha256
  `34ed0f9bd9431af045bb63d9324ae620ad0536653740e9bb163a2e1fcb973be6`), built
  from source with the default CPU backend into a venv in the scratch directory.
  It vendors llama.cpp as a submodule; the exact submodule commit is not
  recoverable from the sdist (no `.git`), so the pin is the sdist hash.  The
  `llama_print_system_info()` string is stored in every raw teacher record.
* Decoding: temperature 0, `top_k` 1, seed 105, `n_ctx` 4096, **2 threads**, run
  under `nice -n 19` (ADJ104 trains on the same cores).  Extraction output is
  constrained by the JSON-schema grammar in `schema.json`; yes/no judging by a
  two-word grammar.

## Throughput measured on this box

The machine is a 4-core VM shared with at least two other jobs
(`load average` 8-10 throughout); my processes ran at `nice 19` and got
roughly one core's worth.  Numbers are therefore *pessimistic and noisy*.

Micro-benchmark (`n_ctx` 2048, 2 threads, nice 19, one prompt of ~190 tokens and
48 generated tokens, 22:29 UTC):

| Model | prompt processing | generation |
|---|---|---|
| Qwen3-8B Q4_K_M | 14.8 tok/s | 2.57 tok/s |
| Phi-4-mini Q4_K_M | 66.9 tok/s | 4.11 tok/s |

In-pipeline (real-report labelling, includes prompt processing of ~1,450-token prompts whose
~900-token system prefix is cached, 16 documents, `dataset_manifest.json` `measurements`):

| | generated tokens | wall | effective |
|---|---|---|---|
| Qwen3-8B | 6,893 | 3,473 s | 2.0 tok/s generated, 217 s/document |
| Phi-4-mini | 6,632 | 1,965 s | 3.4 tok/s generated, 123 s/document |

The paraphrase pilot (20 notes, Qwen3 write + Phi-4-mini judge + extraction) took 24.2 minutes.
Grammar-constrained extraction with Phi-4-mini took 60-250 s per call before a
repetition-loop guard was added (greedy decoding under a JSON grammar repeated
the same fact object up to the token cap); the guard stops at the first repeated
fact object.
