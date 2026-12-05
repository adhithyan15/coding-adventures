# build-tool: deps=lua/test_bootstrap
luarocks remove --force coding-adventures-clr-simulator 2>/dev/null || true
luarocks make --local coding-adventures-clr-simulator-0.1.0-1.rockspec
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_clr_simulator.lua
