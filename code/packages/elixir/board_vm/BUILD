# build-tool: deps=elixir/test_bootstrap,rust/board-vm-arduino,rust/board-vm-asm,rust/board-vm-bluetooth,rust/board-vm-client,rust/board-vm-device,rust/board-vm-esp-rom,rust/board-vm-esp32,rust/board-vm-fake-peripherals,rust/board-vm-host,rust/board-vm-ir,rust/board-vm-language-core,rust/board-vm-pico,rust/board-vm-protocol,rust/board-vm-runtime,rust/board-vm-serial,rust/board-vm-stream,rust/board-vm-targets,rust/board-vm-uno-r4,rust/board-vm-virtual,rust/erl-nif-bridge,rust/md5,rust/objc-bridge
#
# Build the Board VM native extension (the shared Rust core, bound through
# erl-nif-bridge), copy it into priv/, then format-check and test with
# coverage. The build tool runs each non-comment line as a separate
# subprocess from the package root, so multi-step lines chain with &&.
#
# The tests need deliberate panics, behind the panic-probe feature. So: build
# with it, test, then build again without it, so that the library left in
# priv/ is the release one, and show that it is.
#
# The probe-enabled library must not outlive the tests, passing or not: a
# trap deletes it. (Each line is its own shell, so it is all one line.)
trap 'rm -f priv/board_vm_native.so native/board_vm_native/target/release/libboard_vm_native.so native/board_vm_native/target/release/libboard_vm_native.dylib' EXIT; trap 'exit 130' INT TERM; (cd native/board_vm_native && cargo build --release --locked --features panic-probe) && (cd native/board_vm_native && cargo test --release --locked --features panic-probe) && mkdir -p priv && { cp native/board_vm_native/target/release/libboard_vm_native.dylib priv/board_vm_native.so 2>/dev/null || cp native/board_vm_native/target/release/libboard_vm_native.so priv/board_vm_native.so; } && mix deps.get --quiet && mix format --check-formatted && mix test --cover && elixir check_release.exs probes priv/board_vm_native.so
cd native/board_vm_native && cargo build --release --locked
{ cp native/board_vm_native/target/release/libboard_vm_native.dylib priv/board_vm_native.so 2>/dev/null || cp native/board_vm_native/target/release/libboard_vm_native.so priv/board_vm_native.so; }
elixir check_release.exs release priv/board_vm_native.so
