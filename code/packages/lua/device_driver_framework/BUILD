# build-tool: deps=lua/test_bootstrap
luarocks make --local coding-adventures-device-driver-framework-0.1.0-1.rockspec
luac -p src/coding_adventures/device_driver_framework/init.lua tests/test_device_driver_framework.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_device_driver_framework.lua
