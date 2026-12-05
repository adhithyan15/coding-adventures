# build-tool: deps=lua/test_bootstrap
luac -p src/coding_adventures/url_parser/init.lua tests/test_url_parser.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_url_parser.lua
