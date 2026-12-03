# build-tool: deps=lua/test_bootstrap
luarocks make --local --deps-mode=none coding-adventures-in-memory-data-store-protocol-0.1.0-1.rockspec
luac -p src/coding_adventures/in_memory_data_store_protocol/init.lua tests/test_protocol.lua
(cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_protocol.lua)
