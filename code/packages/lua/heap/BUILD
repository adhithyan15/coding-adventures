# build-tool: deps=lua/test_bootstrap
luarocks make --local --deps-mode=none coding-adventures-heap-0.1.0-1.rockspec
luac -p src/coding_adventures/heap/init.lua tests/test_heap.lua
(cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_heap.lua)
