# build-tool: deps=lua/test_bootstrap
luarocks make --local --deps-mode=none coding-adventures-hazard-detection-0.1.0-1.rockspec
luac -p src/coding_adventures/hazard_detection/init.lua tests/test_hazard_detection.lua
(cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_hazard_detection.lua)
