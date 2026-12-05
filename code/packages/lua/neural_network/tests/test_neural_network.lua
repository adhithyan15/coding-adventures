package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local NN = require("coding_adventures.neural_network")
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

add_test("neural_network/builds_a_tiny_weighted_graph", function()
    local graph = NN.create_neural_graph("tiny")
    NN.add_input(graph, "x0")
    NN.add_input(graph, "x1")
    NN.add_constant(graph, "bias", 1.0)
    NN.add_weighted_sum(graph, "sum", { NN.wi("x0", 0.25, "x0_to_sum"), NN.wi("x1", 0.75, "x1_to_sum"), NN.wi("bias", -1.0, "bias_to_sum") })
    NN.add_activation(graph, "relu", "sum", "relu", {}, "sum_to_relu")
    NN.add_output(graph, "out", "relu", "prediction", {}, "relu_to_out")
    expect(#graph:incoming_edges("sum")).to_be(3)
    local order = graph:topological_sort()
    expect(order[#order]).to_be("out")
end)

add_test("neural_network/builds_xor_with_hidden_edges", function()
    local network = NN.create_xor_network()
    local found = false
    for _, edge in ipairs(network.graph:edges()) do
        if edge.id == "h_or_to_out" then
            found = true
        end
    end
    expect(found).to_be(true)
end)

os.exit(Harness.run_main(suite), true)
