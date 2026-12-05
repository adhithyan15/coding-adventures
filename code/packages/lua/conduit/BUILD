# build-tool: deps=lua/test_bootstrap
cd ext/conduit_native && cargo build --release && cd ../..
python3 -c "import glob,shutil,sys,os; libs=glob.glob('ext/conduit_native/target/release/libconduit_native.*'); src=next((l for l in libs if l.endswith(('.so','.dylib','.dll'))),None); sys.exit('no libconduit_native found') if not src else shutil.copy(src,'conduit/conduit_native.dll' if os.name=='nt' else 'conduit/conduit_native.so')"
luarocks install luasocket 2>/dev/null || true
luac -p conduit/*.lua tests/*.lua
cd tests && LUA_PATH="../?.lua;../?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;$(luarocks path --lr-path 2>/dev/null || true);;" LUA_CPATH="../?.so;../?.dll;$(luarocks path --lr-cpath 2>/dev/null || true);;" sh -c 'lua test_halt.lua && lua test_request.lua && lua test_handler_context.lua && lua test_application.lua && lua test_server.lua'
