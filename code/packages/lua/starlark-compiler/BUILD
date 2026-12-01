# build-tool: deps=lua/test_bootstrap
luac -p src/coding_adventures/starlark_compiler/constants.lua src/coding_adventures/starlark_compiler/messages.lua src/coding_adventures/starlark_compiler/errors.lua src/coding_adventures/starlark_compiler/opcodes.lua src/coding_adventures/starlark_compiler/init.lua tests/test_starlark_compiler.lua tests/check_coverage.lua
cd tests && LUA_PATH="./?.lua;../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_starlark_compiler.lua
cd tests && LUA_PATH="./?.lua;../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua check_coverage.lua
