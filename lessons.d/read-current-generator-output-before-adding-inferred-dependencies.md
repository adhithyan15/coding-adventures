---
category: BUILD files & dependency management
---

# Read current generator output before adding inferred dependencies

During Journal coverage-tool adoption, an old README example suggested that
capability generation imported the capability-cage library. The plan initially
added that dependency. The current generator instead emits self-contained
standard-library code, so the proposed dependency was unnecessary.

Inspect the pinned generator implementation and its actual output before
changing a module manifest. Compare generated imports with the module closure,
then run the normal tidy and build checks. A README example describes intent
or an earlier implementation; it does not establish the current dependency
set or enforcement boundary.

Generated production source still belongs in the tool's production inventory.
An unrelated analyzer limitation remains a separate, explicit result; neither
an unnecessary dependency nor a renamed module repairs that limitation.
