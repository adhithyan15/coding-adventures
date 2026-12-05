# build-tool: deps=lua/test_bootstrap
luarocks make --local --deps-mode=none coding-adventures-hyperloglog-0.1.0-1.rockspec
luac -p src/coding_adventures/hyperloglog/init.lua tests/test_hyperloglog.lua
(cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_hyperloglog.lua)
