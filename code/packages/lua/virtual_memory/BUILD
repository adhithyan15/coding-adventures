# build-tool: deps=lua/test_bootstrap
luarocks make --local coding-adventures-virtual-memory-0.1.0-1.rockspec
luac -p src/coding_adventures/virtual_memory/init.lua tests/test_virtual_memory.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_virtual_memory.lua
