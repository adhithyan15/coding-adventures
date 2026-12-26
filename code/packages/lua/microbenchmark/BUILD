# The LuaRocks trees are package-private temporary directories, so this build
# never writes the shared ~/.luarocks tree that other Lua BUILDs lock
# (issue #22497). tools/build.sh and tools/coverage.sh read both variables.
tree=$(mktemp -d "${TMPDIR:-/tmp}/ca-lua-microbenchmark-rocks.XXXXXX") && trap 'rm -rf "$tree"' EXIT && CA_LUAROCKS_TREE="$tree/rocks" CA_LUAROCKS_COVERAGE_TREE="$tree/coverage" sh tools/build.sh
