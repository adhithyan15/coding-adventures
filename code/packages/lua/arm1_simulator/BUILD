# build-tool: deps=lua/test_bootstrap
luarocks remove --force coding-adventures-arm1-simulator 2>/dev/null || true
luarocks make --local --no-manifest coding-adventures-arm1-simulator-0.1.0-1.rockspec
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_arm1_simulator.lua
