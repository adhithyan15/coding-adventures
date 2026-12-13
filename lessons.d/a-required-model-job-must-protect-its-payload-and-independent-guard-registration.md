---
category: CI & GitHub Actions
---

# A required model job must protect its payload and independent guard registration

Independent review of NN57 found that all 46 existing wiring checks still passed
when the model step gained `if: false`, its validator gained `|| true`, or its
required metadata guard invocation disappeared. The job and roll-up remained
present, but those identities did not establish that the payload actually ran.
The real shell also changed a child exit of 17 into success under `|| true`.

Retain executable failing controls before the repair. Check the one owned step's
literal unconditional command and explicit repository-root directory, then use
the already required metadata-consumer checker to protect guard registration
independently. Check the metadata header and plain unique invocation as well as
the job result. Select that checker as an actual assurance input. Keep other
models free to share the compiler job; pinning the entire job to one payload
would break later adoption. These stdlib profile checks do not prove arbitrary
YAML or shell programs safe, source equivalence, or general CWE absence.
