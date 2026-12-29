# build-tool: deps=rust/board-vm-cli
luarocks install --local busted
luarocks install --local luacov
cargo build --locked --manifest-path ../../rust/Cargo.toml -p board-vm-cli --bin board-vm-session --target-dir ../../rust/target
cd tests && rm -f luacov.stats.out luacov.report.out && export PATH="$(luarocks path --lr-bin):$PATH" && export LUA_PATH="../src/?.lua;../src/?/init.lua;./?.lua;$(luarocks path --lr-path);;" && export LUA_CPATH="$(luarocks path --lr-cpath);;" && BOARD_VM_SESSION_BIN="$PWD/../../../rust/target/debug/board-vm-session" busted . --verbose --coverage --coverage-config-file=../.luacov --pattern=test_ && luacov -c ../.luacov
