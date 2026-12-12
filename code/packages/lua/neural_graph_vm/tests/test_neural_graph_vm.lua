package.path = "../src/?.lua;../src/?/init.lua;../../neural_network/src/?.lua;../../neural_network/src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local NN = require("coding_adventures.neural_network")
local VM = require("coding_adventures.neural_graph_vm")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Expect = tb.Expect
local Verdict = tb.Verdict
local expect = Expect.expect

local function tiny_graph()
    local graph = NN.create_neural_graph("tiny")
    NN.add_input(graph, "x0")
    NN.add_input(graph, "x1")
    NN.add_constant(graph, "bias", 1.0)
    NN.add_weighted_sum(graph, "sum", { NN.wi("x0", 0.25, "x0_to_sum"), NN.wi("x1", 0.75, "x1_to_sum"), NN.wi("bias", -1.0, "bias_to_sum") })
    NN.add_activation(graph, "relu", "sum", "relu", {}, "sum_to_relu")
    NN.add_output(graph, "out", "relu", "prediction", {}, "relu_to_out")
    return graph
end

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

add_test("neural_graph_vm/runs_the_tiny_weighted_sum", function()
    local bytecode = VM.compile_neural_graph_to_bytecode(tiny_graph())
    local prediction = VM.run_neural_bytecode_forward(bytecode, { x0 = 4.0, x1 = 8.0 }).prediction
    expect(math.abs(prediction - 6.0) < 1e-9).to_be(true)
end)

add_test("neural_graph_vm/runs_xor", function()
    local bytecode = VM.compile_neural_network_to_bytecode(NN.create_xor_network())
    local cases = { {0, 0, 0}, {0, 1, 1}, {1, 0, 1}, {1, 1, 0} }
    for _, case in ipairs(cases) do
        local prediction = VM.run_neural_bytecode_forward(bytecode, { x0 = case[1], x1 = case[2] }).prediction
        if case[3] == 1 then
            expect(prediction).to_be_greater_than(0.99)
        else
            expect(prediction).to_be_less_than(0.01)
        end
    end
end)

os.exit(Harness.run_main(suite), true)
