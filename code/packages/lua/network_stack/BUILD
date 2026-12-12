# build-tool: deps=lua/test_bootstrap
luarocks remove --force coding-adventures-network-stack 2>/dev/null || true
luarocks make --local --deps-mode=none coding-adventures-network-stack-0.1.0-1.rockspec
luac -p src/coding_adventures/network_stack/init.lua tests/test_network_stack.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_network_stack.lua
