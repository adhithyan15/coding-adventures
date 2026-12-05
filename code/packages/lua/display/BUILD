# build-tool: deps=lua/test_bootstrap
luac -p src/coding_adventures/display/init.lua tests/test_display.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_display.lua
