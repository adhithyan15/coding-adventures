# build-tool: deps=lua/test_bootstrap
luarocks remove --force coding-adventures-cpu-pipeline 2>/dev/null || true
luarocks make --local coding-adventures-cpu-pipeline-0.1.0-1.rockspec
luac -p src/coding_adventures/cpu_pipeline/init.lua src/coding_adventures/cpu_pipeline/config.lua src/coding_adventures/cpu_pipeline/pipeline.lua src/coding_adventures/cpu_pipeline/token.lua tests/test_cpu_pipeline.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_cpu_pipeline.lua
