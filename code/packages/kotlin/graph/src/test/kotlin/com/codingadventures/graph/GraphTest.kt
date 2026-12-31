package com.codingadventures.graph

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = GraphTest()
    val bipartite = BipartiteTest()

    add(suite, "graph/undirectedEdgesAreSymmetric", t::undirectedEdgesAreSymmetric)
    add(suite, "graph/traversalsUseSharedHelpers", t::traversalsUseSharedHelpers)
    add(suite, "graph/connectedComponentsSplitDisconnectedSubgraphs", t::connectedComponentsSplitDisconnectedSubgraphs)
    add(suite, "graph/removingMissingNodeThrows", t::removingMissingNodeThrows)
    add(suite, "graph/propertyBagsTrackGraphNodeAndEdgeMetadata", t::propertyBagsTrackGraphNodeAndEdgeMetadata)
    add(suite, "graph/bipartiteBasicCasesAndReadOnly", bipartite::basicCasesAndReadOnly)
    add(suite, "graph/bipartiteFiniteColorAssignments", bipartite::finiteColorAssignments)
    add(suite, "graph/bipartiteSeededMutationReplayAndWrongResult", bipartite::seededMutationReplayAndWrongResult)
    add(suite, "graph/bipartiteDeepPath", bipartite::deepPath)

    exitProcess(L0Runner.runMain(suite, args))
}

private fun add(suite: Suite, id: String, body: () -> Unit) {
    suite.add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

class GraphTest {

    fun undirectedEdgesAreSymmetric() {
        val graph = Graph()
        graph.addEdge("A", "B", 2.5)

        expect(graph.hasEdge("A", "B")).toBeTrue()
        expect(graph.hasEdge("B", "A")).toBeTrue()
        expect(graph.edgeWeight("A", "B")).toBe(2.5)
        expect(graph.edgeWeight("B", "A")).toBe(2.5)
    }

    fun traversalsUseSharedHelpers() {
        val graph = Graph()
        graph.addEdge("A", "B")
        graph.addEdge("B", "C")
        graph.addEdge("A", "D")

        expect(graph.breadthFirst("A")).toBe(listOf("A", "B", "D", "C"))
        expect(graph.depthFirst("A")).toBe(listOf("A", "B", "C", "D"))
    }

    fun connectedComponentsSplitDisconnectedSubgraphs() {
        val graph = Graph()
        graph.addEdge("A", "B")
        graph.addEdge("C", "D")
        graph.addNode("E")

        val components = graph.connectedComponents()
        expect(components.size).toBe(3)
        expect(components[0]).toBe(setOf("A", "B"))
        expect(components[1]).toBe(setOf("C", "D"))
        expect(components[2]).toBe(setOf("E"))
        expect(graph.isConnected()).toBeFalse()
    }

    fun removingMissingNodeThrows() {
        val graph = Graph()
        expectThrown { graph.removeNode("missing") }.toThrow<NodeNotFoundError>()
    }

    fun propertyBagsTrackGraphNodeAndEdgeMetadata() {
        val graph = Graph()

        graph.setGraphProperty("name", "city-map")
        graph.setGraphProperty("version", 1)
        expect(graph.graphProperties()["name"]).toBe("city-map")
        expect(graph.graphProperties()["version"]).toBe(1)
        graph.removeGraphProperty("version")
        expect(graph.graphProperties().containsKey("version")).toBeFalse()

        graph.addNode("A", mapOf("kind" to "input"))
        graph.addNode("A", mapOf("trainable" to false))
        graph.setNodeProperty("A", "slot", 0)
        expect(graph.nodeProperties("A")["kind"]).toBe("input")
        expect(graph.nodeProperties("A")["trainable"]).toBe(false)
        expect(graph.nodeProperties("A")["slot"]).toBe(0)
        graph.removeNodeProperty("A", "slot")
        expect(graph.nodeProperties("A").containsKey("slot")).toBeFalse()

        graph.addEdge("A", "B", 2.5, mapOf("role" to "distance"))
        expect(graph.edgeProperties("B", "A")["role"]).toBe("distance")
        expect(graph.edgeProperties("B", "A")["weight"]).toBe(2.5)
        graph.setEdgeProperty("B", "A", "weight", 7.0)
        expect(graph.edgeWeight("A", "B")).toBe(7.0)
        graph.setEdgeProperty("A", "B", "trainable", true)
        graph.removeEdgeProperty("A", "B", "role")
        expect(graph.edgeProperties("A", "B")["trainable"]).toBe(true)
        expect(graph.edgeProperties("A", "B").containsKey("role")).toBeFalse()

        graph.removeEdge("A", "B")
        expectThrown { graph.edgeProperties("A", "B") }.toThrow<EdgeNotFoundError>()
    }
}
