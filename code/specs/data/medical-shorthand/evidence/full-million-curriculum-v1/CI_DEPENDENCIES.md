# Numerical CI dependency review

The numerical/native medical job passed at implementation head
`069792b52f05f38368a4b84a37f178fb8dd61512`, but the repository metadata job
[failed](https://github.com/adhithyan15/coding-adventures/actions/runs/50774678835/job/156697408790)
because its installer used a requirements file. The central inventory requires
inline package names. The workflow now exposes these existing numerical
dependencies explicitly, using the qualified research versions:

| Package | Version | Role |
|---|---|---|
| NumPy | 2.2.6 | Local inference, numeric assets and cache arrays |
| JAX | 0.4.38 | CPU autodifferentiation and gradient updates |
| jaxlib | 0.4.38 | Compiled CPU numerical backend |
| Optax | 0.2.4 | AdamW, clipping and learning-rate schedule |
| Chex | 0.1.90 | Pinned Optax/JAX support dependency |

The workflow runs standard-library `unittest`; it does not need the separate
pytest, coverage or Ruff development tools in the training requirements file.
The active training environment and its requirements were not changed.

The hosted job now has an explicit dependency-admission prerequisite using the
unchanged policy checker against trusted `origin/main`. The current unapproved
names fail that prerequisite and block numerical acquisition. Every existing
numerical/native test command is retained; a blocked job is not reported as a
successful numerical qualification.

The five names are outside the current trusted `python-tools` approved set.
The [dependency policy](../../../../../scripts/third_party_dependency_policy.py)
reports “New dependency names require explicit review” and compares candidate
allowlists against a trusted base whose approved set may only shrink. The
[existing policy guidance](../../../../NN62-normalization-warrant-model-ci.md)
also forbids quietly widening that set or hiding an installer to evade it.

Adopting this numerical job therefore needs an explicitly reviewed trusted-base
dependency update, including central hashed pins. No allowlist, gate or required
test has been weakened or removed here. The local full numerical qualification
and saved model evidence are separate from a claim that all CI is green.

The central Python-3.13 resolver additionally reports missing pins for JAX,
jaxlib, Optax and Chex and their dependency closure. Its suggested latest
versions are not an instruction to upgrade this qualified Python-3.12 research
runtime. A reviewed integration must retain existing unrelated pins and make
the numerical version scope explicit before CI adoption or merge.

The concrete [proposal](numerical-dependency-review/proposal.json) captures the
actual 13-distribution default/required-extra closure, installed and published
metadata, wheel tags, hashes and licence candidates. It verified **158,155,032
downloaded wheel bytes** against public PyPI metadata without importing or
installing those wheels. The [hash requirements](numerical-dependency-review/qualified-linux-cp312-requirements.txt)
describe this Linux CPython-3.12 platform only. This is an unapproved review
packet, not a security audit, full SBOM or claim that installed files were
independently matched to the downloaded wheel contents. The stopped first
capture and corrected second capture logs are retained.

Owner adoption is tracked in
[issue #22306](https://github.com/adhithyan15/coding-adventures/issues/22306).
Completion of the local training run does not approve these dependencies or
remove the hosted admission requirement.
