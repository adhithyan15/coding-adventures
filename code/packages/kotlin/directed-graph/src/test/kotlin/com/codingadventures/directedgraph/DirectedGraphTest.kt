// Test suite for directed-graph.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.directedgraph

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("directed-graph/topologicalSortOrdersDag") {
        val graph = Graph()
        graph.addEdge("compile", "link")
        graph.addEdge("link", "package")

        expect(graph.topologicalSort()).toBe(listOf("compile", "link", "package"))
        Verdict.Pass
    }

    suite.add("directed-graph/detectsCycles") {
        val graph = Graph()
        graph.addEdge("A", "B")
        graph.addEdge("B", "C")
        graph.addEdge("C", "A")

        expectThrown { graph.topologicalSort() }.toThrow<CycleError>()
        Verdict.Pass
    }

    suite.add("directed-graph/computesTransitiveClosure") {
        val graph = Graph()
        graph.addEdge("A", "B")
        graph.addEdge("B", "C")
        graph.addEdge("A", "D")

        expect(graph.transitiveClosure("A")).toBe(setOf("B", "C", "D"))
        Verdict.Pass
    }

    suite.add("directed-graph/labeledGraphFiltersByLabel") {
        val graph = LabeledDirectedGraph()
        graph.addEdge("locked", "unlocked", "coin")
        graph.addEdge("locked", "locked", "push")

        expect(graph.hasEdge("locked", "unlocked", "coin")).toBeTrue()
        expect(graph.successors("locked", "coin")).toBe(listOf("unlocked"))
        expect(graph.labels("locked", "locked")).toBe(setOf("push"))
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
