// Cargo test runner for wasm32-unknown-unknown, so that the Board VM's host
// tests can run with 32-bit `usize`, as on every board, without any extra
// toolchain.
//
//   CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER="node $PWD/code/scripts/run_board_vm_wasm_test.cjs" \
//     cargo test --release --target wasm32-unknown-unknown -p board-vm-runtime \
//       --features fast-model --test fast_differential --test fast_form
//
// There is no console on this target, so test output is lost and only the
// result is seen: the harness's `main` returns 0 when every test passed, and
// a failed assertion aborts, which traps here. The module may import nothing,
// so it has no host access at all.
const fs = require("fs");

const compiled = new WebAssembly.Module(fs.readFileSync(process.argv[2]));
const imports = WebAssembly.Module.imports(compiled);
if (imports.length !== 0) {
  console.error("the test binary imports host functions", imports);
  process.exit(2);
}
const { exports: wasm } = new WebAssembly.Instance(compiled, {});
try {
  const code = wasm.main(0, 0);
  console.log(`wasm32 tests: main returned ${code}`);
  process.exit(code === 0 ? 0 : 1);
} catch (error) {
  console.error(`wasm32 tests trapped (a test failed): ${error.message}`);
  process.exit(1);
}
