# The integration tests drive the Rust board-vm-session binary this file builds.
# The build tool reads Lua dependencies from the rockspec, which cannot name a
# crate, so the edge is declared: a change to that crate, or to anything it
# links, reruns this package (#24265). BUILD_windows runs no cargo and declares
# nothing.
# build-tool: deps=rust/board-vm-session
luarocks install --local busted
luarocks install --local luacov
cargo build --locked --manifest-path ../../rust/Cargo.toml -p board-vm-session --target-dir ../../rust/target
cd tests && rm -f luacov.stats.out luacov.report.out && export PATH="$(luarocks path --lr-bin):$PATH" && export LUA_PATH="../src/?.lua;../src/?/init.lua;./?.lua;$(luarocks path --lr-path);;" && export LUA_CPATH="$(luarocks path --lr-cpath);;" && BOARD_VM_SESSION_BIN="$PWD/../../../rust/target/debug/board-vm-session" busted . --verbose --coverage --coverage-config-file=../.luacov --pattern=test_ && luacov -c ../.luacov
