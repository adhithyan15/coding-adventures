-- Tests for directed-graph — comprehensive test_bootstrap suite
-- =================================================================
--
-- These tests cover:
--   1. DirectedGraph: empty graph, single node, edges, self-loops,
--      predecessors/successors, topological sort, cycle detection,
--      transitive closure, independent groups, affected nodes.
--   2. LabeledGraph: all labeled edge operations, label filtering,
--      algorithm delegation, complex scenarios.
--   3. Visualization: DOT, Mermaid, and ASCII table formats for
--      both unlabeled and labeled graphs.
--
-- Test organization mirrors the Go test files to ensure full parity.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local dg = require("coding_adventures.directed_graph")
local DirectedGraph = dg.DirectedGraph
local LabeledGraph = dg.LabeledGraph
local viz = dg.visualization

local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()

-- =========================================================================
-- Version
-- =========================================================================

suite:add("version/has_version", function()
    expect(dg.VERSION).to_be("0.1.0")
    return Verdict.pass()
end)

-- =========================================================================
-- DirectedGraph — Empty graph tests
-- =========================================================================

suite:add("dg_empty/no_nodes", function()
    local g = DirectedGraph.new()
    expect(#g:nodes()).to_be(0)
    return Verdict.pass()
end)

suite:add("dg_empty/no_edges", function()
    local g = DirectedGraph.new()
    expect(#g:edges()).to_be(0)
    return Verdict.pass()
end)

suite:add("dg_empty/empty_topological_sort", function()
    local g = DirectedGraph.new()
    local result, err = g:topological_sort()
    expect(err).to_be_nil()
    expect(#result).to_be(0)
    return Verdict.pass()
end)

suite:add("dg_empty/size_0", function()
    local g = DirectedGraph.new()
    expect(g:size()).to_be(0)
    return Verdict.pass()
end)

suite:add("dg_empty/no_cycle", function()
    local g = DirectedGraph.new()
    expect(g:has_cycle()).to_be(false)
    return Verdict.pass()
end)

suite:add("dg_empty/empty_independent_groups", function()
    local g = DirectedGraph.new()
    local groups, err = g:independent_groups()
    expect(err).to_be_nil()
    expect(#groups).to_be(0)
    return Verdict.pass()
end)

-- =========================================================================
-- DirectedGraph — Single node tests
-- =========================================================================

suite:add("dg_single_node/adds_and_finds", function()
    local g = DirectedGraph.new()
    g:add_node("A")
    expect(g:has_node("A")).to_be(true)
    expect(g:size()).to_be(1)
    return Verdict.pass()
end)

suite:add("dg_single_node/add_node_idempotent", function()
    local g = DirectedGraph.new()
    g:add_node("A")
    g:add_node("A")
    expect(g:size()).to_be(1)
    return Verdict.pass()
end)

suite:add("dg_single_node/removes_node", function()
    local g = DirectedGraph.new()
    g:add_node("A")
    local ok, err = g:remove_node("A")
    expect(ok).to_be(true)
    expect(err).to_be_nil()
    expect(g:has_node("A")).to_be(false)
    return Verdict.pass()
end)

suite:add("dg_single_node/remove_nonexistent_error", function()
    local g = DirectedGraph.new()
    local ok, err = g:remove_node("X")
    expect(ok).to_be_nil()
    expect(err.type).to_be("node_not_found")
    expect(err.node).to_be("X")
    return Verdict.pass()
end)

suite:add("dg_single_node/has_node_false_nonexistent", function()
    local g = DirectedGraph.new()
    expect(g:has_node("Z")).to_be(false)
    return Verdict.pass()
end)

-- =========================================================================
-- DirectedGraph — Edge tests
-- =========================================================================

suite:add("dg_edges/adds_edge", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    expect(g:has_edge("A", "B")).to_be(true)
    expect(g:has_edge("B", "A")).to_be(false)  -- directed!
    return Verdict.pass()
end)

suite:add("dg_edges/implicitly_adds_nodes", function()
    local g = DirectedGraph.new()
    g:add_edge("X", "Y")
    expect(g:has_node("X")).to_be(true)
    expect(g:has_node("Y")).to_be(true)
    return Verdict.pass()
end)

suite:add("dg_edges/panics_on_self_loop", function()
    local g = DirectedGraph.new()
    expect(function()
        g:add_edge("A", "A")
    end).to_throw()
    return Verdict.pass()
end)

suite:add("dg_edges/removes_edge", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    local ok, err = g:remove_edge("A", "B")
    expect(ok).to_be(true)
    expect(err).to_be_nil()
    expect(g:has_edge("A", "B")).to_be(false)
    -- Nodes should still exist
    expect(g:has_node("A")).to_be(true)
    expect(g:has_node("B")).to_be(true)
    return Verdict.pass()
end)

suite:add("dg_edges/remove_nonexistent_edge_error", function()
    local g = DirectedGraph.new()
    g:add_node("A")
    local ok, err = g:remove_edge("A", "B")
    expect(ok).to_be_nil()
    expect(err.type).to_be("edge_not_found")
    return Verdict.pass()
end)

suite:add("dg_edges/remove_node_cleans_incident_edges", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    g:add_edge("B", "C")
    g:remove_node("B")
    expect(g:has_edge("A", "B")).to_be(false)
    expect(g:has_edge("B", "C")).to_be(false)
    return Verdict.pass()
end)

suite:add("dg_edges/edges_returns_sorted_pairs", function()
    local g = DirectedGraph.new()
    g:add_edge("C", "D")
    g:add_edge("A", "B")
    local edges = g:edges()
    expect(edges[1]).to_equal({"A", "B"})
    expect(edges[2]).to_equal({"C", "D"})
    return Verdict.pass()
end)

suite:add("dg_edges/has_edge_false_nonexistent", function()
    local g = DirectedGraph.new()
    expect(g:has_edge("X", "Y")).to_be(false)
    return Verdict.pass()
end)

suite:add("dg_edges/add_edge_idempotent", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    g:add_edge("A", "B")
    local edges = g:edges()
    expect(#edges).to_be(1)
    return Verdict.pass()
end)

-- =========================================================================
-- DirectedGraph — Self-loop (allowed) tests
-- =========================================================================

suite:add("dg_self_loop/allows_self_loop", function()
    local g = DirectedGraph.new_allow_self_loops()
    g:add_edge("A", "A")
    expect(g:has_edge("A", "A")).to_be(true)
    return Verdict.pass()
end)

suite:add("dg_self_loop/has_node_after_self_loop", function()
    local g = DirectedGraph.new_allow_self_loops()
    g:add_edge("A", "A")
    expect(g:has_node("A")).to_be(true)
    expect(g:size()).to_be(1)
    return Verdict.pass()
end)

suite:add("dg_self_loop/appears_in_successors", function()
    local g = DirectedGraph.new_allow_self_loops()
    g:add_edge("A", "A")
    local succs = g:successors("A")
    expect(#succs).to_be(1)
    expect(succs[1]).to_be("A")
    return Verdict.pass()
end)

suite:add("dg_self_loop/appears_in_predecessors", function()
    local g = DirectedGraph.new_allow_self_loops()
    g:add_edge("A", "A")
    local preds = g:predecessors("A")
    expect(#preds).to_be(1)
    expect(preds[1]).to_be("A")
    return Verdict.pass()
end)

suite:add("dg_self_loop/is_cycle", function()
    local g = DirectedGraph.new_allow_self_loops()
    g:add_edge("A", "A")
    expect(g:has_cycle()).to_be(true)
    return Verdict.pass()
end)

suite:add("dg_self_loop/topological_sort_fails", function()
    local g = DirectedGraph.new_allow_self_loops()
    g:add_edge("A", "A")
    local result, err = g:topological_sort()
    expect(result).to_be_nil()
    expect(err.type).to_be("cycle")
    return Verdict.pass()
end)

suite:add("dg_self_loop/mixed_self_loop_and_normal", function()
    local g = DirectedGraph.new_allow_self_loops()
    g:add_edge("A", "A")
    g:add_edge("A", "B")
    g:add_edge("B", "C")
    expect(g:has_edge("A", "A")).to_be(true)
    expect(g:has_edge("A", "B")).to_be(true)
    expect(g:size()).to_be(3)
    return Verdict.pass()
end)

suite:add("dg_self_loop/removes_self_loop_edge", function()
    local g = DirectedGraph.new_allow_self_loops()
    g:add_edge("A", "A")
    local ok = g:remove_edge("A", "A")
    expect(ok).to_be(true)
    expect(g:has_edge("A", "A")).to_be(false)
    -- Node should still exist
    expect(g:has_node("A")).to_be(true)
    return Verdict.pass()
end)

suite:add("dg_self_loop/removes_node_with_self_loop", function()
    local g = DirectedGraph.new_allow_self_loops()
    g:add_edge("A", "A")
    g:add_edge("A", "B")
    g:remove_node("A")
    expect(g:has_node("A")).to_be(false)
    expect(g:has_edge("A", "A")).to_be(false)
    expect(g:has_edge("A", "B")).to_be(false)
    return Verdict.pass()
end)

suite:add("dg_self_loop/edges_output_sorted", function()
    local g = DirectedGraph.new_allow_self_loops()
    g:add_edge("A", "A")
    g:add_edge("A", "B")
    local edges = g:edges()
    expect(#edges).to_be(2)
    expect(edges[1]).to_equal({"A", "A"})
    expect(edges[2]).to_equal({"A", "B"})
    return Verdict.pass()
end)

suite:add("dg_self_loop/default_graph_rejects_self_loops", function()
    local g = DirectedGraph.new()
    expect(function()
        g:add_edge("X", "X")
    end).to_throw()
    return Verdict.pass()
end)

suite:add("dg_self_loop/normal_edges_work", function()
    local g = DirectedGraph.new_allow_self_loops()
    g:add_edge("X", "Y")
    expect(g:has_edge("X", "Y")).to_be(true)
    return Verdict.pass()
end)

suite:add("dg_self_loop/transitive_closure_includes_self_loop", function()
    local g = DirectedGraph.new_allow_self_loops()
    g:add_edge("A", "A")
    g:add_edge("A", "B")
    local closure = g:transitive_closure("A")
    expect(closure["A"]).to_be(true)
    expect(closure["B"]).to_be(true)
    return Verdict.pass()
end)

-- =========================================================================
-- DirectedGraph — Predecessors and Successors
-- =========================================================================

suite:add("dg_neighbors/predecessors_sorted", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    g:add_edge("C", "B")
    local preds = g:predecessors("B")
    expect(#preds).to_be(2)
    expect(preds[1]).to_be("A")
    expect(preds[2]).to_be("C")
    return Verdict.pass()
end)

suite:add("dg_neighbors/successors_sorted", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    g:add_edge("A", "C")
    local succs = g:successors("A")
    expect(#succs).to_be(2)
    expect(succs[1]).to_be("B")
    expect(succs[2]).to_be("C")
    return Verdict.pass()
end)

suite:add("dg_neighbors/predecessors_nonexistent_error", function()
    local g = DirectedGraph.new()
    local preds, err = g:predecessors("X")
    expect(preds).to_be_nil()
    expect(err.type).to_be("node_not_found")
    return Verdict.pass()
end)

suite:add("dg_neighbors/successors_nonexistent_error", function()
    local g = DirectedGraph.new()
    local succs, err = g:successors("X")
    expect(succs).to_be_nil()
    expect(err.type).to_be("node_not_found")
    return Verdict.pass()
end)

suite:add("dg_neighbors/empty_predecessors_root", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    local preds = g:predecessors("A")
    expect(#preds).to_be(0)
    return Verdict.pass()
end)

suite:add("dg_neighbors/empty_successors_leaf", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    local succs = g:successors("B")
    expect(#succs).to_be(0)
    return Verdict.pass()
end)

-- =========================================================================
-- DirectedGraph — Linear chain: A -> B -> C -> D
-- =========================================================================

local function build_linear_chain()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    g:add_edge("B", "C")
    g:add_edge("C", "D")
    return g
end

suite:add("dg_linear/topological_sort", function()
    local g = build_linear_chain()
    local result = g:topological_sort()
    expect(result).to_equal({"A", "B", "C", "D"})
    return Verdict.pass()
end)

suite:add("dg_linear/independent_groups", function()
    local g = build_linear_chain()
    local groups = g:independent_groups()
    expect(#groups).to_be(4)
    expect(groups[1]).to_equal({"A"})
    expect(groups[2]).to_equal({"B"})
    expect(groups[3]).to_equal({"C"})
    expect(groups[4]).to_equal({"D"})
    return Verdict.pass()
end)

suite:add("dg_linear/no_cycle", function()
    local g = build_linear_chain()
    expect(g:has_cycle()).to_be(false)
    return Verdict.pass()
end)

-- =========================================================================
-- DirectedGraph — Diamond: A->B, A->C, B->D, C->D
-- =========================================================================

local function build_diamond()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    g:add_edge("A", "C")
    g:add_edge("B", "D")
    g:add_edge("C", "D")
    return g
end

suite:add("dg_diamond/independent_groups", function()
    local g = build_diamond()
    local groups = g:independent_groups()
    expect(#groups).to_be(3)
    expect(groups[1]).to_equal({"A"})
    expect(groups[2]).to_equal({"B", "C"})
    expect(groups[3]).to_equal({"D"})
    return Verdict.pass()
end)

suite:add("dg_diamond/transitive_closure_a", function()
    local g = build_diamond()
    local closure = g:transitive_closure("A")
    expect(closure["B"]).to_be(true)
    expect(closure["C"]).to_be(true)
    expect(closure["D"]).to_be(true)
    return Verdict.pass()
end)

suite:add("dg_diamond/transitive_dependents_d_empty", function()
    local g = build_diamond()
    local deps = g:transitive_dependents("D")
    local count = 0
    for _ in pairs(deps) do count = count + 1 end
    expect(count).to_be(0)
    return Verdict.pass()
end)

suite:add("dg_diamond/transitive_dependents_a", function()
    local g = build_diamond()
    local deps = g:transitive_dependents("A")
    expect(deps["B"]).to_be(true)
    expect(deps["C"]).to_be(true)
    expect(deps["D"]).to_be(true)
    return Verdict.pass()
end)

suite:add("dg_diamond/no_cycle", function()
    local g = build_diamond()
    expect(g:has_cycle()).to_be(false)
    return Verdict.pass()
end)

-- =========================================================================
-- DirectedGraph — Cycle detection
-- =========================================================================

suite:add("dg_cycle/detects_3_node_cycle", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    g:add_edge("B", "C")
    g:add_edge("C", "A")
    expect(g:has_cycle()).to_be(true)
    return Verdict.pass()
end)

suite:add("dg_cycle/topological_sort_fails", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    g:add_edge("B", "C")
    g:add_edge("C", "A")
    local result, err = g:topological_sort()
    expect(result).to_be_nil()
    expect(err.type).to_be("cycle")
    return Verdict.pass()
end)

suite:add("dg_cycle/diamond_no_cycle", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    g:add_edge("A", "C")
    g:add_edge("B", "D")
    g:add_edge("C", "D")
    expect(g:has_cycle()).to_be(false)
    return Verdict.pass()
end)

suite:add("dg_cycle/independent_groups_fails", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    g:add_edge("B", "A")
    local groups, err = g:independent_groups()
    expect(groups).to_be_nil()
    expect(err.type).to_be("cycle")
    return Verdict.pass()
end)

-- =========================================================================
-- DirectedGraph — Affected nodes
-- =========================================================================

suite:add("dg_affected/leaf_only_itself", function()
    local g = build_diamond()
    local affected = g:affected_nodes({D = true})
    expect(affected["D"]).to_be(true)
    local count = 0
    for _ in pairs(affected) do count = count + 1 end
    expect(count).to_be(1)
    return Verdict.pass()
end)

suite:add("dg_affected/root_affects_all", function()
    local g = build_diamond()
    local affected = g:affected_nodes({A = true})
    expect(affected["A"]).to_be(true)
    expect(affected["B"]).to_be(true)
    expect(affected["C"]).to_be(true)
    expect(affected["D"]).to_be(true)
    return Verdict.pass()
end)

suite:add("dg_affected/middle_affects_downstream", function()
    local g = build_diamond()
    local affected = g:affected_nodes({B = true})
    expect(affected["B"]).to_be(true)
    expect(affected["D"]).to_be(true)
    local count = 0
    for _ in pairs(affected) do count = count + 1 end
    expect(count).to_be(2)
    return Verdict.pass()
end)

suite:add("dg_affected/nonexistent_empty", function()
    local g = build_diamond()
    local affected = g:affected_nodes({X = true})
    local count = 0
    for _ in pairs(affected) do count = count + 1 end
    expect(count).to_be(0)
    return Verdict.pass()
end)

suite:add("dg_affected/affected_nodes_list_sorted", function()
    local g = build_diamond()
    local list = g:affected_nodes_list({A = true})
    expect(list).to_equal({"A", "B", "C", "D"})
    return Verdict.pass()
end)

suite:add("dg_affected/affected_nodes_list_leaf", function()
    local g = build_diamond()
    local list = g:affected_nodes_list({D = true})
    expect(list).to_equal({"D"})
    return Verdict.pass()
end)

-- =========================================================================
-- DirectedGraph — Transitive closure errors
-- =========================================================================

suite:add("dg_closure_errors/transitive_closure_nonexistent", function()
    local g = DirectedGraph.new()
    local result, err = g:transitive_closure("X")
    expect(result).to_be_nil()
    expect(err.type).to_be("node_not_found")
    return Verdict.pass()
end)

suite:add("dg_closure_errors/transitive_dependents_nonexistent", function()
    local g = DirectedGraph.new()
    local result, err = g:transitive_dependents("X")
    expect(result).to_be_nil()
    expect(err.type).to_be("node_not_found")
    return Verdict.pass()
end)

-- =========================================================================
-- DirectedGraph — Nodes returns sorted
-- =========================================================================

suite:add("dg_nodes_order/sorted", function()
    local g = DirectedGraph.new()
    g:add_node("C")
    g:add_node("A")
    g:add_node("B")
    expect(g:nodes()).to_equal({"A", "B", "C"})
    return Verdict.pass()
end)

-- =========================================================================
-- DirectedGraph — Real repo dependency graph
-- =========================================================================

local function build_repo_graph()
    local g = DirectedGraph.new()
    for _, pkg in ipairs({
        "logic-gates", "grammar-tools", "virtual-machine",
        "jvm-simulator", "clr-simulator", "wasm-simulator",
        "intel4004-simulator", "html-renderer",
    }) do
        g:add_node(pkg)
    end
    g:add_edge("logic-gates", "arithmetic")
    g:add_edge("arithmetic", "cpu-simulator")
    g:add_edge("cpu-simulator", "arm-simulator")
    g:add_edge("cpu-simulator", "riscv-simulator")
    g:add_edge("grammar-tools", "lexer")
    g:add_edge("lexer", "parser")
    g:add_edge("grammar-tools", "parser")
    g:add_edge("lexer", "bytecode-compiler")
    g:add_edge("parser", "bytecode-compiler")
    g:add_edge("virtual-machine", "bytecode-compiler")
    g:add_edge("lexer", "pipeline")
    g:add_edge("parser", "pipeline")
    g:add_edge("bytecode-compiler", "pipeline")
    g:add_edge("virtual-machine", "pipeline")
    g:add_edge("arm-simulator", "assembler")
    g:add_edge("virtual-machine", "jit-compiler")
    g:add_edge("assembler", "jit-compiler")
    return g
end

suite:add("dg_repo/no_cycle", function()
    local g = build_repo_graph()
    expect(g:has_cycle()).to_be(false)
    return Verdict.pass()
end)

suite:add("dg_repo/topological_sort_all_nodes", function()
    local g = build_repo_graph()
    local order = g:topological_sort()
    expect(#order).to_be(g:size())
    return Verdict.pass()
end)

suite:add("dg_repo/topological_sort_respects_edges", function()
    local g = build_repo_graph()
    local order = g:topological_sort()
    local pos = {}
    for i, n in ipairs(order) do
        pos[n] = i
    end
    for _, edge in ipairs(g:edges()) do
        expect(pos[edge[1]]).to_be_less_than(pos[edge[2]])
    end
    return Verdict.pass()
end)

suite:add("dg_repo/independent_groups_level_0_roots", function()
    local g = build_repo_graph()
    local groups = g:independent_groups()
    local level0 = {}
    for _, n in ipairs(groups[1]) do
        level0[n] = true
    end
    for _, root in ipairs({"logic-gates", "grammar-tools", "virtual-machine",
                            "jvm-simulator", "clr-simulator"}) do
        expect(level0[root]).to_be(true)
    end
    return Verdict.pass()
end)

-- =========================================================================
-- Error constructors
-- =========================================================================

suite:add("errors/cycle_error", function()
    local err = dg.CycleError()
    expect(err.type).to_be("cycle")
    expect(err.message).to_be("graph contains a cycle")
    return Verdict.pass()
end)

suite:add("errors/node_not_found_error", function()
    local err = dg.NodeNotFoundError("X")
    expect(err.type).to_be("node_not_found")
    expect(err.node).to_be("X")
    expect(err.message).to_contain("X")
    return Verdict.pass()
end)

suite:add("errors/edge_not_found_error", function()
    local err = dg.EdgeNotFoundError("A", "B")
    expect(err.type).to_be("edge_not_found")
    expect(err.from).to_be("A")
    expect(err.to).to_be("B")
    return Verdict.pass()
end)

suite:add("errors/label_not_found_error", function()
    local err = dg.LabelNotFoundError("A", "B", "compile")
    expect(err.type).to_be("label_not_found")
    expect(err.from).to_be("A")
    expect(err.to).to_be("B")
    expect(err.label).to_be("compile")
    return Verdict.pass()
end)

-- =========================================================================
-- LabeledGraph — Empty graph tests
-- =========================================================================

suite:add("lg_empty/no_nodes", function()
    local lg = LabeledGraph.new()
    expect(#lg:nodes()).to_be(0)
    return Verdict.pass()
end)

suite:add("lg_empty/no_edges", function()
    local lg = LabeledGraph.new()
    expect(#lg:edges()).to_be(0)
    return Verdict.pass()
end)

suite:add("lg_empty/size_0", function()
    local lg = LabeledGraph.new()
    expect(lg:size()).to_be(0)
    return Verdict.pass()
end)

suite:add("lg_empty/empty_topological_sort", function()
    local lg = LabeledGraph.new()
    local result, err = lg:topological_sort()
    expect(err).to_be_nil()
    expect(#result).to_be(0)
    return Verdict.pass()
end)

suite:add("lg_empty/no_cycle", function()
    local lg = LabeledGraph.new()
    expect(lg:has_cycle()).to_be(false)
    return Verdict.pass()
end)

-- =========================================================================
-- LabeledGraph — Node operations
-- =========================================================================

suite:add("lg_node/adds_node", function()
    local lg = LabeledGraph.new()
    lg:add_node("A")
    expect(lg:has_node("A")).to_be(true)
    expect(lg:size()).to_be(1)
    return Verdict.pass()
end)

suite:add("lg_node/add_node_idempotent", function()
    local lg = LabeledGraph.new()
    lg:add_node("A")
    lg:add_node("A")
    expect(lg:size()).to_be(1)
    return Verdict.pass()
end)

suite:add("lg_node/removes_node", function()
    local lg = LabeledGraph.new()
    lg:add_node("A")
    local ok = lg:remove_node("A")
    expect(ok).to_be(true)
    expect(lg:has_node("A")).to_be(false)
    return Verdict.pass()
end)

suite:add("lg_node/remove_nonexistent_error", function()
    local lg = LabeledGraph.new()
    local ok, err = lg:remove_node("X")
    expect(ok).to_be_nil()
    expect(err.type).to_be("node_not_found")
    return Verdict.pass()
end)

suite:add("lg_node/remove_node_cleans_labels", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("B", "C", "test")
    lg:remove_node("B")
    expect(lg:has_edge("A", "B")).to_be(false)
    expect(lg:has_edge("B", "C")).to_be(false)
    local labels = lg:labels("A", "B")
    local count = 0
    for _ in pairs(labels) do count = count + 1 end
    expect(count).to_be(0)
    return Verdict.pass()
end)

suite:add("lg_node/nodes_sorted", function()
    local lg = LabeledGraph.new()
    lg:add_node("C")
    lg:add_node("A")
    lg:add_node("B")
    expect(lg:nodes()).to_equal({"A", "B", "C"})
    return Verdict.pass()
end)

-- =========================================================================
-- LabeledGraph — Edge operations (single label)
-- =========================================================================

suite:add("lg_edge/adds_edge_with_label", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    expect(lg:has_edge("A", "B")).to_be(true)
    expect(lg:has_edge_with_label("A", "B", "compile")).to_be(true)
    return Verdict.pass()
end)

suite:add("lg_edge/implicitly_adds_nodes", function()
    local lg = LabeledGraph.new()
    lg:add_edge("X", "Y", "dep")
    expect(lg:has_node("X")).to_be(true)
    expect(lg:has_node("Y")).to_be(true)
    return Verdict.pass()
end)

suite:add("lg_edge/edges_directed", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    expect(lg:has_edge("B", "A")).to_be(false)
    return Verdict.pass()
end)

suite:add("lg_edge/self_loop_panics_default", function()
    local lg = LabeledGraph.new()
    expect(function()
        lg:add_edge("A", "A", "loop")
    end).to_throw()
    return Verdict.pass()
end)

suite:add("lg_edge/self_loop_allowed", function()
    local lg = LabeledGraph.new_allow_self_loops()
    lg:add_edge("A", "A", "retry")
    expect(lg:has_edge("A", "A")).to_be(true)
    expect(lg:has_edge_with_label("A", "A", "retry")).to_be(true)
    return Verdict.pass()
end)

-- =========================================================================
-- LabeledGraph — Multiple labels on same edge
-- =========================================================================

suite:add("lg_multi_label/supports_multiple", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("A", "B", "test")
    expect(lg:has_edge_with_label("A", "B", "compile")).to_be(true)
    expect(lg:has_edge_with_label("A", "B", "test")).to_be(true)
    return Verdict.pass()
end)

suite:add("lg_multi_label/edges_one_triple_per_label", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("A", "B", "test")
    local edges = lg:edges()
    expect(#edges).to_be(2)
    expect(edges[1]).to_equal({"A", "B", "compile"})
    expect(edges[2]).to_equal({"A", "B", "test"})
    return Verdict.pass()
end)

suite:add("lg_multi_label/labels_returns_all", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("A", "B", "test")
    lg:add_edge("A", "B", "runtime")
    local labels = lg:labels("A", "B")
    expect(labels["compile"]).to_be(true)
    expect(labels["test"]).to_be(true)
    expect(labels["runtime"]).to_be(true)
    return Verdict.pass()
end)

suite:add("lg_multi_label/labels_empty_nonexistent", function()
    local lg = LabeledGraph.new()
    local labels = lg:labels("X", "Y")
    local count = 0
    for _ in pairs(labels) do count = count + 1 end
    expect(count).to_be(0)
    return Verdict.pass()
end)

suite:add("lg_multi_label/duplicate_label_noop", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("A", "B", "compile")
    local labels = lg:labels("A", "B")
    local count = 0
    for _ in pairs(labels) do count = count + 1 end
    expect(count).to_be(1)
    return Verdict.pass()
end)

-- =========================================================================
-- LabeledGraph — Remove edge (with labels)
-- =========================================================================

suite:add("lg_remove_edge/removes_single_label", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    local ok = lg:remove_edge("A", "B", "compile")
    expect(ok).to_be(true)
    expect(lg:has_edge("A", "B")).to_be(false)
    expect(lg:has_edge_with_label("A", "B", "compile")).to_be(false)
    return Verdict.pass()
end)

suite:add("lg_remove_edge/removes_one_label_persists", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("A", "B", "test")
    lg:remove_edge("A", "B", "compile")
    expect(lg:has_edge("A", "B")).to_be(true)
    expect(lg:has_edge_with_label("A", "B", "compile")).to_be(false)
    expect(lg:has_edge_with_label("A", "B", "test")).to_be(true)
    return Verdict.pass()
end)

suite:add("lg_remove_edge/nonexistent_edge_error", function()
    local lg = LabeledGraph.new()
    local ok, err = lg:remove_edge("A", "B", "x")
    expect(ok).to_be_nil()
    expect(err.type).to_be("edge_not_found")
    return Verdict.pass()
end)

suite:add("lg_remove_edge/nonexistent_label_error", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    local ok, err = lg:remove_edge("A", "B", "nonexistent")
    expect(ok).to_be_nil()
    expect(err.type).to_be("label_not_found")
    return Verdict.pass()
end)

suite:add("lg_remove_edge/removing_all_labels_removes_edge", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("A", "B", "test")
    lg:remove_edge("A", "B", "compile")
    lg:remove_edge("A", "B", "test")
    expect(lg:has_edge("A", "B")).to_be(false)
    -- Nodes should still exist
    expect(lg:has_node("A")).to_be(true)
    expect(lg:has_node("B")).to_be(true)
    return Verdict.pass()
end)

-- =========================================================================
-- LabeledGraph — HasEdge / HasEdgeWithLabel
-- =========================================================================

suite:add("lg_has_edge/empty_graph", function()
    local lg = LabeledGraph.new()
    expect(lg:has_edge("X", "Y")).to_be(false)
    return Verdict.pass()
end)

suite:add("lg_has_edge/with_label_empty_graph", function()
    local lg = LabeledGraph.new()
    expect(lg:has_edge_with_label("X", "Y", "z")).to_be(false)
    return Verdict.pass()
end)

suite:add("lg_has_edge/with_label_wrong_label", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    expect(lg:has_edge_with_label("A", "B", "wrong")).to_be(false)
    return Verdict.pass()
end)

-- =========================================================================
-- LabeledGraph — Successors / Predecessors
-- =========================================================================

suite:add("lg_neighbors/successors_all", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("A", "C", "test")
    local succs = lg:successors("A")
    expect(succs).to_equal({"B", "C"})
    return Verdict.pass()
end)

suite:add("lg_neighbors/successors_nonexistent_error", function()
    local lg = LabeledGraph.new()
    local succs, err = lg:successors("X")
    expect(succs).to_be_nil()
    expect(err.type).to_be("node_not_found")
    return Verdict.pass()
end)

suite:add("lg_neighbors/successors_with_label", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("A", "C", "test")
    lg:add_edge("A", "D", "compile")
    local succs = lg:successors_with_label("A", "compile")
    expect(succs).to_equal({"B", "D"})
    return Verdict.pass()
end)

suite:add("lg_neighbors/successors_with_label_nonexistent_node", function()
    local lg = LabeledGraph.new()
    local succs, err = lg:successors_with_label("X", "compile")
    expect(succs).to_be_nil()
    expect(err.type).to_be("node_not_found")
    return Verdict.pass()
end)

suite:add("lg_neighbors/successors_with_label_nonexistent_label", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    local succs = lg:successors_with_label("A", "nonexistent")
    expect(#succs).to_be(0)
    return Verdict.pass()
end)

suite:add("lg_neighbors/predecessors_all", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "C", "compile")
    lg:add_edge("B", "C", "test")
    local preds = lg:predecessors("C")
    expect(preds).to_equal({"A", "B"})
    return Verdict.pass()
end)

suite:add("lg_neighbors/predecessors_nonexistent_error", function()
    local lg = LabeledGraph.new()
    local preds, err = lg:predecessors("X")
    expect(preds).to_be_nil()
    expect(err.type).to_be("node_not_found")
    return Verdict.pass()
end)

suite:add("lg_neighbors/predecessors_with_label", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "C", "compile")
    lg:add_edge("B", "C", "test")
    lg:add_edge("D", "C", "compile")
    local preds = lg:predecessors_with_label("C", "compile")
    expect(preds).to_equal({"A", "D"})
    return Verdict.pass()
end)

suite:add("lg_neighbors/predecessors_with_label_nonexistent_node", function()
    local lg = LabeledGraph.new()
    local preds, err = lg:predecessors_with_label("X", "compile")
    expect(preds).to_be_nil()
    expect(err.type).to_be("node_not_found")
    return Verdict.pass()
end)

suite:add("lg_neighbors/predecessors_with_label_nonexistent_label", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    local preds = lg:predecessors_with_label("B", "nonexistent")
    expect(#preds).to_be(0)
    return Verdict.pass()
end)

-- =========================================================================
-- LabeledGraph — Algorithm delegation
-- =========================================================================

suite:add("lg_alg/topological_sort", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("B", "C", "compile")
    local result = lg:topological_sort()
    expect(result).to_equal({"A", "B", "C"})
    return Verdict.pass()
end)

suite:add("lg_alg/has_cycle_dag", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "dep")
    lg:add_edge("B", "C", "dep")
    expect(lg:has_cycle()).to_be(false)
    return Verdict.pass()
end)

suite:add("lg_alg/has_cycle_cyclic", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "dep")
    lg:add_edge("B", "C", "dep")
    lg:add_edge("C", "A", "dep")
    expect(lg:has_cycle()).to_be(true)
    return Verdict.pass()
end)

suite:add("lg_alg/transitive_closure", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("B", "C", "compile")
    lg:add_edge("A", "D", "test")
    local closure = lg:transitive_closure("A")
    expect(closure["B"]).to_be(true)
    expect(closure["C"]).to_be(true)
    expect(closure["D"]).to_be(true)
    return Verdict.pass()
end)

suite:add("lg_alg/transitive_closure_nonexistent", function()
    local lg = LabeledGraph.new()
    local result, err = lg:transitive_closure("X")
    expect(result).to_be_nil()
    expect(err.type).to_be("node_not_found")
    return Verdict.pass()
end)

-- =========================================================================
-- LabeledGraph — graph() accessor
-- =========================================================================

suite:add("lg_graph/returns_underlying", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    local g = lg:graph()
    expect(g).to_be_defined()
    expect(g:has_edge("A", "B")).to_be(true)
    return Verdict.pass()
end)

suite:add("lg_graph/independent_groups", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("A", "C", "compile")
    lg:add_edge("B", "D", "test")
    lg:add_edge("C", "D", "test")
    local groups = lg:graph():independent_groups()
    expect(#groups).to_be(3)
    return Verdict.pass()
end)

suite:add("lg_graph/affected_nodes", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("B", "C", "compile")
    local affected = lg:graph():affected_nodes({A = true})
    local count = 0
    for _ in pairs(affected) do count = count + 1 end
    expect(count).to_be(3)
    return Verdict.pass()
end)

-- =========================================================================
-- LabeledGraph — Complex scenarios
-- =========================================================================

suite:add("lg_complex/diamond_mixed_labels", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("A", "C", "test")
    lg:add_edge("B", "D", "compile")
    lg:add_edge("C", "D", "runtime")

    local order = lg:topological_sort()
    expect(#order).to_be(4)

    local compile_succs = lg:successors_with_label("A", "compile")
    expect(compile_succs).to_equal({"B"})

    local test_succs = lg:successors_with_label("A", "test")
    expect(test_succs).to_equal({"C"})
    return Verdict.pass()
end)

suite:add("lg_complex/build_system_scenario", function()
    local lg = LabeledGraph.new()
    lg:add_node("logic-gates")
    lg:add_edge("logic-gates", "arithmetic", "compile")
    lg:add_edge("arithmetic", "cpu-simulator", "compile")
    lg:add_edge("logic-gates", "test-harness", "test")

    local compile_succs = lg:successors_with_label("logic-gates", "compile")
    expect(compile_succs).to_equal({"arithmetic"})

    local test_succs = lg:successors_with_label("logic-gates", "test")
    expect(test_succs).to_equal({"test-harness"})

    local all_succs = lg:successors("logic-gates")
    expect(#all_succs).to_be(2)
    return Verdict.pass()
end)

suite:add("lg_complex/edges_sorted_triples", function()
    local lg = LabeledGraph.new()
    lg:add_edge("C", "D", "z")
    lg:add_edge("A", "B", "a")
    lg:add_edge("A", "B", "b")
    local edges = lg:edges()
    expect(#edges).to_be(3)
    expect(edges[1]).to_equal({"A", "B", "a"})
    expect(edges[2]).to_equal({"A", "B", "b"})
    expect(edges[3]).to_equal({"C", "D", "z"})
    return Verdict.pass()
end)

suite:add("lg_complex/labels_returns_copy", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    local labels = lg:labels("A", "B")
    labels["hacked"] = true
    local internal_labels = lg:labels("A", "B")
    expect(internal_labels["hacked"]).to_be_nil()
    return Verdict.pass()
end)

suite:add("lg_complex/remove_node_multiple_labels", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("A", "B", "test")
    lg:add_edge("B", "C", "runtime")
    lg:remove_node("B")
    expect(lg:has_edge("A", "B")).to_be(false)
    expect(lg:has_edge("B", "C")).to_be(false)
    local labels = lg:labels("A", "B")
    local count = 0
    for _ in pairs(labels) do count = count + 1 end
    expect(count).to_be(0)
    return Verdict.pass()
end)

suite:add("lg_complex/self_loop_multiple_labels", function()
    local lg = LabeledGraph.new_allow_self_loops()
    lg:add_edge("A", "A", "retry")
    lg:add_edge("A", "A", "refresh")
    local labels = lg:labels("A", "A")
    expect(labels["retry"]).to_be(true)
    expect(labels["refresh"]).to_be(true)
    return Verdict.pass()
end)

suite:add("lg_complex/remove_self_loop_labels_one_by_one", function()
    local lg = LabeledGraph.new_allow_self_loops()
    lg:add_edge("A", "A", "retry")
    lg:add_edge("A", "A", "refresh")
    lg:remove_edge("A", "A", "retry")
    expect(lg:has_edge("A", "A")).to_be(true)
    lg:remove_edge("A", "A", "refresh")
    expect(lg:has_edge("A", "A")).to_be(false)
    return Verdict.pass()
end)

suite:add("lg_complex/isolated_node_topo_sort", function()
    local lg = LabeledGraph.new()
    lg:add_node("isolated")
    lg:add_edge("A", "B", "dep")
    local order = lg:topological_sort()
    expect(#order).to_be(3)
    return Verdict.pass()
end)

suite:add("lg_complex/edges_after_removal", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("A", "B", "test")
    lg:remove_edge("A", "B", "compile")
    local edges = lg:edges()
    expect(#edges).to_be(1)
    expect(edges[1]).to_equal({"A", "B", "test"})
    return Verdict.pass()
end)

-- =========================================================================
-- Visualization — DOT format
-- =========================================================================

suite:add("viz_dot/simple_graph", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    local dot = viz.to_dot(g)
    expect(dot).to_contain("digraph G")
    expect(dot).to_contain("A -> B")
    expect(dot).to_contain("rankdir=LR")
    return Verdict.pass()
end)

suite:add("viz_dot/custom_options", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    local dot = viz.to_dot(g, {name = "MyGraph", rankdir = "TB"})
    expect(dot).to_contain("digraph MyGraph")
    expect(dot).to_contain("rankdir=TB")
    return Verdict.pass()
end)

suite:add("viz_dot/initial_state_marker", function()
    local g = DirectedGraph.new()
    g:add_node("start")
    local dot = viz.to_dot(g, {initial = "start"})
    expect(dot).to_contain("[shape=none]")
    expect(dot).to_contain("-> start")
    return Verdict.pass()
end)

suite:add("viz_dot/node_attributes", function()
    local g = DirectedGraph.new()
    g:add_node("A")
    local dot = viz.to_dot(g, {
        node_attrs = {A = {shape = "circle"}}
    })
    expect(dot).to_contain("shape=circle")
    return Verdict.pass()
end)

suite:add("viz_dot/isolated_nodes", function()
    local g = DirectedGraph.new()
    g:add_node("isolated")
    local dot = viz.to_dot(g)
    expect(dot).to_contain("isolated")
    return Verdict.pass()
end)

suite:add("viz_labeled_dot/labeled_edges", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    local dot = viz.labeled_to_dot(lg)
    expect(dot).to_contain('label="compile"')
    return Verdict.pass()
end)

suite:add("viz_labeled_dot/combines_multiple_labels", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("A", "B", "test")
    local dot = viz.labeled_to_dot(lg)
    expect(dot).to_contain('label="compile, test"')
    return Verdict.pass()
end)

suite:add("viz_labeled_dot/initial_state", function()
    local lg = LabeledGraph.new()
    lg:add_node("start")
    local dot = viz.labeled_to_dot(lg, {initial = "start"})
    expect(dot).to_contain("-> start")
    return Verdict.pass()
end)

-- =========================================================================
-- Visualization — Mermaid format
-- =========================================================================

suite:add("viz_mermaid/simple_graph", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    local mermaid = viz.to_mermaid(g)
    expect(mermaid).to_contain("graph LR")
    expect(mermaid).to_contain("A --> B")
    return Verdict.pass()
end)

suite:add("viz_mermaid/custom_direction", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    local mermaid = viz.to_mermaid(g, "TD")
    expect(mermaid).to_contain("graph TD")
    return Verdict.pass()
end)

suite:add("viz_mermaid/defaults_lr", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    local mermaid = viz.to_mermaid(g)
    expect(mermaid).to_contain("graph LR")
    return Verdict.pass()
end)

suite:add("viz_labeled_mermaid/labeled_edges", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    local mermaid = viz.labeled_to_mermaid(lg)
    expect(mermaid).to_contain("A -->|compile| B")
    return Verdict.pass()
end)

suite:add("viz_labeled_mermaid/combines_multiple_labels", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "compile")
    lg:add_edge("A", "B", "test")
    local mermaid = viz.labeled_to_mermaid(lg)
    expect(mermaid).to_contain("|compile, test|")
    return Verdict.pass()
end)

-- =========================================================================
-- Visualization — ASCII table format
-- =========================================================================

suite:add("viz_ascii/adjacency_table", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    g:add_edge("A", "C")
    local tbl = viz.to_ascii_table(g)
    expect(tbl).to_contain("Node")
    expect(tbl).to_contain("Successors")
    expect(tbl).to_contain("B, C")
    return Verdict.pass()
end)

suite:add("viz_ascii/dash_for_leaf_nodes", function()
    local g = DirectedGraph.new()
    g:add_edge("A", "B")
    local tbl = viz.to_ascii_table(g)
    -- B has no successors, should show "-"
    expect(tbl).to_contain("| -")
    return Verdict.pass()
end)

suite:add("viz_ascii/empty_graph", function()
    local g = DirectedGraph.new()
    local tbl = viz.to_ascii_table(g)
    expect(tbl).to_contain("Node")
    expect(tbl).to_contain("Successors")
    return Verdict.pass()
end)

suite:add("viz_labeled_ascii/transition_table", function()
    local lg = LabeledGraph.new_allow_self_loops()
    lg:add_edge("locked", "unlocked", "coin")
    lg:add_edge("unlocked", "locked", "push")
    lg:add_edge("locked", "locked", "push")
    lg:add_edge("unlocked", "unlocked", "coin")
    local tbl = viz.labeled_to_ascii_table(lg)
    expect(tbl).to_contain("State")
    expect(tbl).to_contain("coin")
    expect(tbl).to_contain("push")
    return Verdict.pass()
end)

suite:add("viz_labeled_ascii/no_label_graph", function()
    local lg = LabeledGraph.new()
    lg:add_node("A")
    lg:add_node("B")
    local tbl = viz.labeled_to_ascii_table(lg)
    expect(tbl).to_contain("State")
    expect(tbl).to_contain("A")
    expect(tbl).to_contain("B")
    return Verdict.pass()
end)

suite:add("viz_labeled_ascii/dash_for_missing_transitions", function()
    local lg = LabeledGraph.new()
    lg:add_edge("A", "B", "x")
    lg:add_node("C")
    local tbl = viz.labeled_to_ascii_table(lg)
    -- C has no transitions, should show "-"
    expect(tbl).to_contain("-")
    return Verdict.pass()
end)

local code = Harness.run_main(suite)
os.exit(code, true)
