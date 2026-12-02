# build-tool: deps=lua/test_bootstrap
luarocks remove --force coding-adventures-cpu-simulator 2>/dev/null || true
luarocks make --local coding-adventures-cpu-simulator-0.1.0-1.rockspec
luac -p src/coding_adventures/cpu_simulator/init.lua src/coding_adventures/cpu_simulator/memory.lua src/coding_adventures/cpu_simulator/register_file.lua tests/test_cpu_simulator.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_cpu_simulator.lua
