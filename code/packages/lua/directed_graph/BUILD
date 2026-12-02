# build-tool: deps=lua/test_bootstrap
luac -p src/coding_adventures/directed_graph/init.lua src/coding_adventures/directed_graph/labeled_graph.lua src/coding_adventures/directed_graph/visualization.lua tests/test_directed_graph.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_directed_graph.lua
