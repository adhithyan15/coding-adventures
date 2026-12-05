# build-tool: deps=lua/test_bootstrap
luarocks remove --force coding-adventures-jvm-simulator 2>/dev/null || true
luarocks make --local --deps-mode=none coding-adventures-jvm-simulator-0.1.0-1.rockspec
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_jvm_simulator.lua
