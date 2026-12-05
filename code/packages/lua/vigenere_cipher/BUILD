# build-tool: deps=lua/test_bootstrap
luac -p src/coding_adventures/vigenere_cipher/init.lua tests/test_vigenere_cipher.lua tests/test_generated_classical_cipher_fixture.lua
cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_vigenere_cipher.lua && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_generated_classical_cipher_fixture.lua
