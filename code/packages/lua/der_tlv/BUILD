# build-tool: deps=lua/test_bootstrap
luarocks install --local luacheck
luarocks install --local luacov
luarocks make --local --deps-mode=none coding-adventures-der-tlv-0.1.0-1.rockspec
luac -p src/coding_adventures/der_tlv/init.lua tests/test_der_tlv.lua tests/check_coverage.lua
eval "$(luarocks path)" && luacheck src tests --std lua54
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_der_tlv.lua
cd tests && rm -f luacov.stats.out luacov.report.out && export PATH="$(luarocks path --lr-bin):$PATH" && export LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;$(luarocks path --lr-path);;" && export LUA_CPATH="$(luarocks path --lr-cpath);;" && lua -lluacov test_der_tlv.lua && luacov -c ../.luacov
cd tests && lua check_coverage.lua
