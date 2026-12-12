# build-tool: deps=lua/test_bootstrap
luarocks make --local --deps-mode=none coding-adventures-fenwick-tree-0.1.0-1.rockspec
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_fenwick_tree.lua
