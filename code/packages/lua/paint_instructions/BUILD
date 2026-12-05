# build-tool: deps=lua/test_bootstrap
luarocks remove --force coding-adventures-paint-instructions 2>/dev/null || true
luarocks make --local --deps-mode=none coding-adventures-paint-instructions-0.1.0-1.rockspec
luac -p src/coding_adventures/paint_instructions/init.lua tests/test_paint_instructions.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_paint_instructions.lua
