# build-tool: deps=lua/test_bootstrap
luarocks install luasocket --local && luac -p src/coding_adventures/tcp_client/init.lua tests/test_tcp_client.lua && cd tests && eval "$(luarocks path --local)" && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;${LUA_PATH};;" lua test_tcp_client.lua
