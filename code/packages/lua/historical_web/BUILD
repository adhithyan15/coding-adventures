# build-tool: deps=lua/test_bootstrap
luarocks make --local --deps-mode=none coding-adventures-historical-web-0.1.0-1.rockspec
luac -p src/coding_adventures/historical_web/init.lua tests/test_historical_web.lua tests/lua_tree_dump.lua tests/check_coverage.lua
(cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" busted . --verbose --pattern=test_)
(cd tests && rm -f luacov.stats.out luacov.report.out && HWEB_COVERAGE=1 LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" busted test_historical_web.lua --coverage --coverage-config-file=../.luacov --pattern=test_ && luacov -c ../.luacov && lua check_coverage.lua)
