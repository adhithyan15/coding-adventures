# build-tool: deps=lua/test_bootstrap
luac -p src/coding_adventures/virtual_machine/init.lua tests/test_virtual_machine.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_virtual_machine.lua
