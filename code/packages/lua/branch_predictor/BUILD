# build-tool: deps=lua/test_bootstrap
luarocks remove --force coding-adventures-branch-predictor 2>/dev/null || true
luarocks make --local coding-adventures-branch-predictor-0.1.0-1.rockspec
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_branch_predictor.lua
