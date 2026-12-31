local script = arg and arg[0] or "tests/test_bipartite.lua"
local root = (script:match("^(.*)[/\\]tests[/\\][^/\\]+$") or ".")
package.path = root .. "/src/?.lua;" .. root .. "/src/?/init.lua;" .. package.path

local graph = require("coding_adventures.graph")
local Graph, Repr = graph.Graph, graph.GraphRepr
local representations = { Repr.ADJACENCY_LIST, Repr.ADJACENCY_MATRIX }
local cases = 0

local function check(expected, actual, context)
    cases = cases + 1
    if expected ~= actual then
        error(string.format("%s: expected=%s actual=%s", context, tostring(expected), tostring(actual)))
    end
end

-- This oracle never calls graph traversal or reads its color state.  It tries
-- every assignment of two colors to the model's vertices and checks each
-- independently stored edge pair.  Its finite bound is deliberately small.
local function assignment_exists(count, edges)
    for assignment = 0, 2 ^ count - 1 do
        local valid = true
        for _, edge in ipairs(edges) do
            local left = (assignment // 2 ^ (edge[1] - 1)) % 2
            local right = (assignment // 2 ^ (edge[2] - 1)) % 2
            if left == right then
                valid = false
                break
            end
        end
        if valid then return true end
    end
    return false
end

local labels = { false, 0, "", "x", "y", "z" }
local edge_pairs = {}
for left = 1, 6 do
    for right = left, 6 do
        edge_pairs[#edge_pairs + 1] = { left, right }
    end
end

-- 1 + 2 + 8 + 64 + 1024 = 1099 subsets, including loops.
for _, repr in ipairs(representations) do
    for count = 0, 4 do
        local pairs = {}
        for _, edge in ipairs(edge_pairs) do
            if edge[2] <= count then pairs[#pairs + 1] = edge end
        end
        for mask = 0, 2 ^ #pairs - 1 do
            local g, model = Graph.new({ repr = repr }), {}
            for i = 1, count do g:add_node(labels[i]) end
            for bit, edge in ipairs(pairs) do
                if (mask // 2 ^ (bit - 1)) % 2 == 1 then
                    -- Zero weights still denote an edge in either storage form.
                    g:add_edge(labels[edge[1]], labels[edge[2]], 0)
                    model[#model + 1] = edge
                end
            end
            check(assignment_exists(count, model), graph.is_bipartite(g),
                string.format("subset repr=%s n=%d mask=%d", repr, count, mask))
        end
    end
end

-- A changing graph exercises edge deletion/reinsertion and disconnected odd
-- cycles.  The seed, operation and history are replayable on failure.
for _, repr in ipairs(representations) do
    local seed, state = 0x5eedd00d, 0x5eedd00d
    local function next_random()
        state = (1664525 * state + 1013904223) % 2 ^ 32
        return state
    end
    local g, live, history = Graph.new({ repr = repr }), {}, {}
    for i = 1, 6 do g:add_node(labels[i]) end
    for step = 1, 500 do
        local edge_id = next_random() % #edge_pairs + 1
        local edge = edge_pairs[edge_id]
        if live[edge_id] then
            assert(g:remove_edge(labels[edge[1]], labels[edge[2]]))
            live[edge_id] = nil
            history[#history + 1] = "-" .. edge_id
        else
            g:add_edge(labels[edge[1]], labels[edge[2]], 0)
            live[edge_id] = true
            history[#history + 1] = "+" .. edge_id
        end
        local model = {}
        for id, present in pairs(live) do
            if present then model[#model + 1] = edge_pairs[id] end
        end
        check(assignment_exists(6, model), graph.is_bipartite(g),
            string.format("replay seed=%d repr=%s step=%d ops=%s", seed, repr, step,
                table.concat(history, ",")))
    end
end

for _, repr in ipairs(representations) do
    local g = Graph.new({ repr = repr })
    g:add_edge(false, 0, 0, { kind = "zero" })
    g:add_edge(0, "", 3)
    g:set_graph_property("owner", "test")
    g:set_node_property(false, "role", "source")
    local nodes_before, edges_before = g:nodes(), g:edges()
    local props_before = g:edge_properties(false, 0)
    local graph_props_before, node_props_before = g:graph_properties(), g:node_properties(false)
    check(true, graph.is_bipartite(g), "mixed labels")
    local nodes_after, edges_after = g:nodes(), g:edges()
    check(#nodes_before, #nodes_after, "read only node count")
    for i, node in ipairs(nodes_before) do
        check(node, nodes_after[i], "read only node label " .. i)
    end
    check(#edges_before, #edges_after, "read only edge count")
    for i, edge in ipairs(edges_before) do
        for field = 1, 3 do
            check(edge[field], edges_after[i][field],
                string.format("read only edge %d field %d", i, field))
        end
    end
    local props_after = g:edge_properties(false, 0)
    check(props_before.kind, props_after.kind, "read only edge kind")
    check(props_before.weight, props_after.weight, "read only edge weight")
    check(graph_props_before.owner, g:graph_properties().owner, "read only graph metadata")
    check(node_props_before.role, g:node_properties(false).role, "read only node metadata")
    g:add_edge("", false)
    check(false, graph.is_bipartite(g), "mixed-label triangle")
    assert(g:remove_edge("", false))
    check(true, graph.is_bipartite(g), "edge removal")
end

local sentinel = { type = "neighbor_failure" }
local result, err = graph.is_bipartite({
    nodes = function() return { "a" } end,
    neighbors = function() return nil, sentinel end,
})
check(nil, result, "neighbor error result")
check(sentinel, err, "neighbor error identity")

-- Negative control: the same acceptance predicate must reject a fabricated
-- false answer for the concrete empty graph.
local empty = Graph.new()
local expected = assignment_exists(0, {})
local function accepts(expected_result, actual_result)
    return expected_result == actual_result
end
check(true, accepts(expected, graph.is_bipartite(empty)), "oracle positive control")
check(false, accepts(expected, false), "wrong Boolean rejected")

for _, repr in ipairs(representations) do
    local count = repr == Repr.ADJACENCY_LIST and 10001 or 255
    local g = Graph.new({ repr = repr })
    for i = 1, count - 1 do g:add_edge(i, i + 1, 0) end
    check(true, graph.is_bipartite(g), "iterative deep path " .. repr)
    g:add_edge(1, count)
    check(count % 2 == 0, graph.is_bipartite(g), "closing path " .. repr)
end

print(string.format("lua/graph bipartite tests passed (%d checks)", cases))
