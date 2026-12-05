# build-tool: deps=lua/test_bootstrap
luac -p src/coding_adventures/progress_bar/init.lua tests/test_progress_bar.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_progress_bar.lua
