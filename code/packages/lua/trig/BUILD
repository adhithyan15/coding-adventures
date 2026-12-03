# build-tool: deps=lua/test_bootstrap
luac -p src/coding_adventures/trig/init.lua tests/test_trig.lua tests/test_conformance.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_trig.lua && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_conformance.lua
