# build-tool: deps=lua/test_bootstrap
luarocks make --local coding-adventures-sql-execution-engine-0.1.0-1.rockspec
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_sql_execution_engine.lua
