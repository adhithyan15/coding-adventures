# Local numerical tooling boundary for the medical research demonstration

The user's dependency constraint is explicit: retain the numerical research
stack locally rather than admitting it into standard repository CI. This
post-experiment change affects qualification and documentation, not trained
weights, scientific methods, clinical rules or captured evidence.

NumPy is required for fresh tiny-reader inference. JAX, JAXlib, Optax and Chex
are additionally required for numerical training/gradient qualification. These
remain optional research dependencies in the existing isolated local environment
and explicit pinned requirements file. No automatic installer is introduced.
The CPU ADJ engine, provenance checks and saved replay use standard-library
Python and existing native binaries without numerical packages.

Remove automatic numerical acquisition and its now-unneeded acquisition job
from the medical workflow. Keep repository-wide dependency policies unchanged.
Standard CI must run the dependency-free source/byte/domain/engine contracts
and real native ADJ fixture/replay tests using a Python process with site
packages disabled. Missing binaries or failing tests must fail normally.
This check must identify itself as contracts/native fixture replay, not complete
reader or training qualification.

Retain every previous numerical test command in an explicit local qualification
entry point/document. Run these only with a deliberately selected existing
local environment; absence of dependencies must fail, never silently skip.
No full-model CI qualification or dependency approval is implied by passing
the standard-library subset. Existing actual local numerical evidence stays
available and unchanged; new numerical qualification logs belong to fresh runs.

Verify the actual standard-library/native CI command locally, the unchanged
dependency inventory, lint/diff checks, and documentation shard rebuild. Preserve
the historical admission failure in the frozen experiment record and explain
this later boundary change in current documentation and PR metadata. Any future
proposal to install numerical tools in standard CI requires separate review.
