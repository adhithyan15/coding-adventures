# build-tool: deps=lua/test_bootstrap
luarocks make --local --deps-mode=none coding-adventures-radix-tree-0.1.0-1.rockspec
luac -p src/coding_adventures/radix_tree/init.lua tests/test_radix_tree.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_radix_tree.lua
