# build-tool: deps=lua/test_bootstrap
luarocks make --local --deps-mode=none coding-adventures-document-html-sanitizer-0.1.0-1.rockspec
cd spec && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua html_sanitizer_spec.lua
