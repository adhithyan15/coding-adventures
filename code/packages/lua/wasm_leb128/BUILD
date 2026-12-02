# build-tool: deps=lua/test_bootstrap
luarocks make --local coding-adventures-wasm-leb128-0.1.0-1.rockspec
luac -p src/coding_adventures/wasm_leb128/init.lua tests/test_wasm_leb128.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_wasm_leb128.lua
