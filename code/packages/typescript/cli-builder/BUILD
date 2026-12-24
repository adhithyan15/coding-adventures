# needs-toolchain: python
# Builds and type-checks only. The tests live in
# code/programs/typescript/cli-builder-test-cli, which depends on this package
# and is therefore rebuilt whenever it changes.
#
# test-bootstrap is still installed because directed-graph and state-machine,
# both dependencies, name it as a dev dependency and the build tool requires
# every such prerequisite.
npm ci --prefix ../test-bootstrap --silent
npm ci --prefix ../directed-graph --silent
npm ci --prefix ../state-machine --silent
npm ci --silent
# The source list in tsconfig.json must match src/ exactly.
python3 ../../../scripts/check_source_list.py .
npm run build
