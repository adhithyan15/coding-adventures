# build-tool: deps=lua/test_bootstrap
luac -p src/coding_adventures/neural_network/init.lua tests/test_neural_network.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_neural_network.lua
