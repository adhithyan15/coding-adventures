# Bind installed context and test sources before input preflight

The installed controller now verifies byte identity and Git mode for exactly 14
context sources and 3 test sources from the already selected tree, before any
ordinary input snapshot or interpreter probe. It shares the bounded row/read/
hash logic with the existing source-plus-input binder and leaves input roles
and the captured plan unchanged. Inert tests use a fake source reader and tree
observer with synthetic path records only.
