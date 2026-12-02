# build-tool: deps=lua/test_bootstrap
luarocks show coding-adventures-nib-parser >/dev/null 2>&1 || (cd ../nib_parser && sh BUILD)
luarocks show coding-adventures-type-checker-protocol >/dev/null 2>&1 || (cd ../type_checker_protocol && sh BUILD)
luarocks make --local --deps-mode=none coding-adventures-nib-type-checker-0.1.0-1.rockspec
luac -p src/coding_adventures/nib_type_checker/init.lua tests/test_nib_type_checker.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../nib_parser/src/?.lua;../../nib_parser/src/?/init.lua;../../type_checker_protocol/src/?.lua;../../type_checker_protocol/src/?/init.lua;../../nib_lexer/src/?.lua;../../nib_lexer/src/?/init.lua;../../parser/src/?.lua;../../parser/src/?/init.lua;../../lexer/src/?.lua;../../lexer/src/?/init.lua;../../grammar_tools/src/?.lua;../../grammar_tools/src/?/init.lua;../../state_machine/src/?.lua;../../state_machine/src/?/init.lua;../../directed_graph/src/?.lua;../../directed_graph/src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_nib_type_checker.lua
