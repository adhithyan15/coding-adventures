# build-tool: deps=lua/test_bootstrap
luac -p src/coding_adventures/pixel_container/init.lua tests/test_pixel_container.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_pixel_container.lua
