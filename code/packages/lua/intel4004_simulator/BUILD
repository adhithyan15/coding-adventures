# build-tool: deps=lua/test_bootstrap
luarocks make --local --deps-mode=none coding-adventures-intel4004-simulator-0.1.0-1.rockspec
luac -p src/coding_adventures/intel4004_simulator/init.lua tests/test_intel4004_simulator.lua
(cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_intel4004_simulator.lua)
