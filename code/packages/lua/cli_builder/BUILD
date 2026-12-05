# build-tool: deps=lua/test_bootstrap
luarocks remove --force coding-adventures-cli-builder 2>/dev/null || true
luarocks make --local coding-adventures-cli-builder-0.1.0-1.rockspec
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_cli_builder.lua
