package.path = "../src/?.lua;" ..
    "../src/?/init.lua;" ..
    "../../test_bootstrap/src/?.lua;" ..
    "../../test_bootstrap/src/?/init.lua;" ..
    "../../nib_lexer/src/?.lua;" ..
    "../../nib_lexer/src/?/init.lua;" ..
    "../../nib_parser/src/?.lua;" ..
    "../../nib_parser/src/?/init.lua;" ..
    "../../nib_type_checker/src/?.lua;" ..
    "../../nib_type_checker/src/?/init.lua;" ..
    "../../nib_ir_compiler/src/?.lua;" ..
    "../../nib_ir_compiler/src/?/init.lua;" ..
    "../../compiler_ir/src/?.lua;" ..
    "../../compiler_ir/src/?/init.lua;" ..
    "../../type_checker_protocol/src/?.lua;" ..
    "../../type_checker_protocol/src/?/init.lua;" ..
    "../../parser/src/?.lua;" ..
    "../../parser/src/?/init.lua;" ..
    "../../lexer/src/?.lua;" ..
    "../../lexer/src/?/init.lua;" ..
    "../../grammar_tools/src/?.lua;" ..
    "../../grammar_tools/src/?/init.lua;" ..
    "../../state_machine/src/?.lua;" ..
    "../../state_machine/src/?/init.lua;" ..
    "../../directed_graph/src/?.lua;" ..
    "../../directed_graph/src/?/init.lua;" ..
    "../../ir_to_wasm_compiler/src/?.lua;" ..
    "../../ir_to_wasm_compiler/src/?/init.lua;" ..
    "../../ir_to_wasm_validator/src/?.lua;" ..
    "../../ir_to_wasm_validator/src/?/init.lua;" ..
    "../../wasm_module_encoder/src/?.lua;" ..
    "../../wasm_module_encoder/src/?/init.lua;" ..
    "../../wasm_validator/src/?.lua;" ..
    "../../wasm_validator/src/?/init.lua;" ..
    "../../wasm_execution/src/?.lua;" ..
    "../../wasm_execution/src/?/init.lua;" ..
    "../../wasm_runtime/src/?.lua;" ..
    "../../wasm_runtime/src/?/init.lua;" ..
    "../../wasm_module_parser/src/?.lua;" ..
    "../../wasm_module_parser/src/?/init.lua;" ..
    "../../wasm_types/src/?.lua;" ..
    "../../wasm_types/src/?/init.lua;" ..
    "../../wasm_opcodes/src/?.lua;" ..
    "../../wasm_opcodes/src/?/init.lua;" ..
    "../../wasm_leb128/src/?.lua;" ..
    "../../wasm_leb128/src/?/init.lua;" ..
    "../../virtual_machine/src/?.lua;" ..
    "../../virtual_machine/src/?/init.lua;" ..
    package.path

local compiler = require("coding_adventures.nib_wasm_compiler")
local wasm_runtime = require("coding_adventures.wasm_runtime")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Expect = tb.Expect
local Verdict = tb.Verdict
local expect = Expect.expect

local suite = Harness.Suite.new()

local function add_test(id, fn)
    suite:add(id, function(ctx)
        local ok, err = pcall(fn, ctx)
        if ok then
            return Verdict.pass()
        end
        if type(err) == "table" and getmetatable(err) == Expect.AssertionError then
            return Verdict.fail("not-deep-equal", tostring(err))
        end
        error(err, 0)
    end)
end

add_test("nib_wasm_compiler/returns_pipeline_artifacts_for_compiled_source", function()
    local result, err = compiler.compile_source("fn answer() -> u4 { return 7; }")
    expect(err).to_be_nil()
    expect(#result.binary).to_be_greater_than(0)
    expect(#(result.raw_ir.instructions or {})).to_be_greater_than(0)
end)

add_test("nib_wasm_compiler/aliases_pack_source_to_compile_source", function()
    local compiled = assert(compiler.compile_source("fn answer() -> u4 { return 7; }"))
    local packed = assert(compiler.pack_source("fn answer() -> u4 { return 7; }"))
    expect(packed.binary).to_be(compiled.binary)
end)

add_test("nib_wasm_compiler/writes_the_encoded_module_to_disk", function()
    local output_path = os.tmpname() .. ".wasm"
    local result, err = compiler.write_wasm_file("fn answer() -> u4 { return 7; }", output_path)
    expect(err).to_be_nil()
    local file = assert(io.open(output_path, "rb"))
    local contents = file:read("*a")
    file:close()
    os.remove(output_path)
    expect(contents).to_be(result.binary)
end)

add_test("nib_wasm_compiler/runs_the_start_path_through_the_wasm_runtime", function()
    local result, err = compiler.compile_source([[
        fn add(a: u4, b: u4) -> u4 { return a +% b; }
        fn main() -> u4 { return add(3, 4); }
    ]])
    expect(err).to_be_nil()
    local runtime = wasm_runtime.WasmRuntime.new()
    local execution_result = runtime:load_and_run(result.binary, "_start", {})
    expect(execution_result).to_equal({ 7 })
end)

add_test("nib_wasm_compiler/runs_an_exported_loop_function_through_the_wasm_runtime", function()
    local result, err = compiler.compile_source([[
        fn count_to(n: u4) -> u4 {
            let acc: u4 = 0;
            for i: u4 in 0..n {
                acc = acc +% 1;
            }
            return acc;
        }
    ]])
    expect(err).to_be_nil()
    local runtime = wasm_runtime.WasmRuntime.new()
    local execution_result = runtime:load_and_run(result.binary, "count_to", { 5 })
    expect(execution_result).to_equal({ 5 })
end)

add_test("nib_wasm_compiler/reports_type_errors_as_package_errors", function()
    local result, err = compiler.compile_source("fn main() { let x: bool = 1 +% 2; }")
    expect(result).to_be_nil()
    expect(err.stage).to_be("type-check")
end)

os.exit(Harness.run_main(suite), true)
