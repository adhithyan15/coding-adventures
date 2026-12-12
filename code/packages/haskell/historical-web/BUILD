# build-tool: deps = haskell/test-bootstrap
# The Darwin GHC bindist links CLT SDK stubs: use the matching CLT linker.
# Keep the selection local to Cabal and its child processes.
if [ "$(uname -s)" = Darwin ]; then export DEVELOPER_DIR=/Library/Developer/CommandLineTools; fi; cabal test all && bash tools/check-coverage.sh
