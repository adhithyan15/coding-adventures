# build-tool: deps=lua/test_bootstrap,lua/neural_network
luac -p src/coding_adventures/neural_graph_vm/init.lua tests/test_neural_graph_vm.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../neural_network/src/?.lua;../../neural_network/src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_neural_graph_vm.lua
