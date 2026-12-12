# Limit cache hashing to affected roots

Incremental builds now hash only selected execution packages and their full
transitive provider closure when change detection supplies an affected set.
Unknown and forced builds retain full execution-set hashing, and execution
reporting is unchanged.
