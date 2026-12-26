# build-tool: deps=python/test-bootstrap,python/conduit
set -e
# conduit-hello is a runnable program, not an installable package.
# It depends on coding-adventures-conduit (the Python conduit package).
# We build the conduit package first (which compiles the Rust extension and
# copies it next to the Python sources), then run the conduit-hello tests with
# the repo's zero-dependency test-bootstrap harness, importing conduit and the
# harness straight from their src/ directories via PYTHONPATH.
#
# Path: this BUILD file runs from code/programs/python/conduit-hello/
#   ../../../ -> code/
#   ../../../packages/python/conduit -> code/packages/python/conduit

# Step 1: Build the conduit package (Rust extension + package tests).
(cd ../../../packages/python/conduit && bash BUILD)

# Step 2: Run the conduit-hello E2E tests.
PYTHONPATH="../../../packages/python/conduit/src:../../../packages/python/test-bootstrap/src" python3 tests/test_conduit_hello.py
