# tools/coverage.sh installs luacov and luafilesystem into a package-private
# temporary tree, so this build never writes the shared ~/.luarocks tree that
# other Lua BUILDs lock (issue #22497). The installed-consumer smoke already
# makes its own temporary tree.
lua tests/run.lua
tree=$(mktemp -d "${TMPDIR:-/tmp}/ca-lua-rank-statistics-coverage.XXXXXX") && trap 'rm -rf "$tree"' EXIT && CA_LUAROCKS_COVERAGE_TREE="$tree" sh tools/coverage.sh
sh tools/installed-consumer-smoke.sh
