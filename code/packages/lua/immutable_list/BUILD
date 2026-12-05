# build-tool: deps=lua/test_bootstrap
luac -p src/coding_adventures/immutable_list/init.lua tests/test_immutable_list.lua
(cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_immutable_list.lua)
