# build-tool: deps=lua/test_bootstrap
luarocks make --local --deps-mode=none coding-adventures-interrupt-handler-0.1.0-1.rockspec
luac -p src/coding_adventures/interrupt_handler/init.lua tests/test_interrupt_handler.lua
(cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_interrupt_handler.lua)
