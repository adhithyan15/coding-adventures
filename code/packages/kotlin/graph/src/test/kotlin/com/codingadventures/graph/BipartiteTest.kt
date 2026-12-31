package com.codingadventures.graph

import com.codingadventures.testbootstrapkt.l0.expect

/**
 * A model built from numbered vertices and an undirected edge set. Its oracle
 * tries every assignment of two colors, rather than traversing the graph. It
 * neither reads Graph's adjacency maps nor calls the implementation under test.
 */
private class ColorModel {
    val nodes = linkedSetOf<Int>()
    val edges = linkedSetOf<Pair<Int, Int>>()

    private fun edge(a: Int, b: Int): Pair<Int, Int> =
        if (a <= b) a to b else b to a

    fun addNode(node: Int) { nodes += node }

    fun addEdge(a: Int, b: Int) {
        nodes += a
        nodes += b
        edges += edge(a, b)
    }

    fun removeEdge(a: Int, b: Int): Boolean = edges.remove(edge(a, b))

    fun hasEdge(a: Int, b: Int): Boolean = edge(a, b) in edges

    fun removeNode(node: Int): Boolean {
        if (!nodes.remove(node)) return false
        edges.removeAll { (a, b) -> a == node || b == node }
        return true
    }

    fun canColor(): Boolean {
        val ordered = nodes.toList()
        val position = ordered.withIndex().associate { (index, node) -> node to index }
        for (assignment in 0 until (1 shl ordered.size)) {
            val valid = edges.all { (a, b) ->
                val aColor = (assignment shr position.getValue(a)) and 1
                val bColor = (assignment shr position.getValue(b)) and 1
                aColor != bColor
            }
            if (valid) return true
        }
        return false
    }
}

private fun accepts(actual: Boolean, model: ColorModel): Boolean = actual == model.canColor()

class BipartiteTest {
    fun basicCasesAndReadOnly() {
        val graph = Graph()
        expect(graph.isBipartite()).toBeTrue()

        val firstA = String(charArrayOf('A'))
        val secondA = String(charArrayOf('A'))
        graph.addNode(firstA)
        graph.addNode("isolated")
        graph.addEdge(secondA, "B", 0.0)
        graph.addEdge("B", "C")
        graph.addEdge("C", "D")
        graph.addEdge("D", firstA)
        expect(graph.nodes().count { it == "A" }).toBe(1)
        expect(graph.edgeWeight("A", "B")).toBe(0.0)
        expect(graph.isBipartite()).toBeTrue()

        graph.addEdge("X", "Y")
        graph.addEdge("Y", "Z")
        graph.addEdge("Z", "X")
        val beforeNodes = graph.nodes()
        val beforeEdges = graph.edges()
        expect(graph.isBipartite()).toBeFalse()
        expect(graph.nodes()).toBe(beforeNodes)
        expect(graph.edges()).toBe(beforeEdges)

        graph.removeEdge("Z", "X")
        expect(graph.isBipartite()).toBeTrue()
        graph.addEdge("X", "Z", 0.0)
        expect(graph.isBipartite()).toBeFalse()
        graph.removeNode("Z")
        expect(graph.isBipartite()).toBeTrue()
        graph.addNode("Z")
        graph.addEdge("Y", "Z")
        expect(graph.isBipartite()).toBeTrue()
        graph.addEdge("loop", "loop", 0.0)
        expect(graph.isBipartite()).toBeFalse()
        graph.removeEdge("loop", "loop")
        expect(graph.isBipartite()).toBeTrue()
    }

    fun finiteColorAssignments() {
        for (size in 0..4) {
            val possible = buildList {
                for (a in 0 until size) for (b in a until size) add(a to b)
            }
            for (mask in 0 until (1 shl possible.size)) {
                val graph = Graph()
                val model = ColorModel()
                for (node in 0 until size) {
                    graph.addNode("N$node")
                    model.addNode(node)
                }
                for ((bit, edge) in possible.withIndex()) {
                    if ((mask and (1 shl bit)) == 0) continue
                    val (a, b) = edge
                    graph.addEdge("N$a", "N$b", if (bit % 2 == 0) 0.0 else 1.0)
                    model.addEdge(a, b)
                }
                val beforeNodes = graph.nodes()
                val beforeEdges = graph.edges()
                val accepted = accepts(graph.isBipartite(), model)
                expect(listOf(size, mask, accepted)).toBe(listOf(size, mask, true))
                expect(graph.nodes()).toBe(beforeNodes)
                expect(graph.edges()).toBe(beforeEdges)
            }
        }
    }

    fun seededMutationReplayAndWrongResult() {
        val seed = 0x5EED1234L
        for (history in 0 until 64) {
            var state = seed + history * 7919L
            fun pick(bound: Int): Int {
                state = (state * 1664525L + 1013904223L) and 0x7fffffffL
                return (state % bound).toInt()
            }

            val graph = Graph()
            val model = ColorModel()
            for (step in 0 until 32) {
                val a = pick(5)
                val b = pick(5)
                when (pick(4)) {
                    0 -> {
                        graph.addNode("N$a")
                        model.addNode(a)
                    }
                    1 -> {
                        graph.addEdge("N$a", "N$b", if (pick(2) == 0) 0.0 else 1.0)
                        model.addEdge(a, b)
                    }
                    2 -> if (model.hasEdge(a, b)) {
                        graph.removeEdge("N$a", "N$b")
                        model.removeEdge(a, b)
                    }
                    else -> if (model.removeNode(a)) graph.removeNode("N$a")
                }

                val beforeNodes = graph.nodes()
                val beforeEdges = graph.edges()
                val accepted = accepts(graph.isBipartite(), model)
                expect(listOf(seed, history, step, accepted)).toBe(listOf(seed, history, step, true))
                expect(graph.nodes()).toBe(beforeNodes)
                expect(graph.edges()).toBe(beforeEdges)
            }
        }

        val triangle = ColorModel().apply {
            addEdge(0, 1)
            addEdge(1, 2)
            addEdge(2, 0)
        }
        val triangleGraph = Graph().apply {
            addEdge("N0", "N1")
            addEdge("N1", "N2")
            addEdge("N2", "N0")
        }
        expect(accepts(triangleGraph.isBipartite(), triangle)).toBeTrue()
        expect(accepts(true, triangle)).toBeFalse()
    }

    fun deepPath() {
        val graph = Graph()
        graph.addNode("N0")
        for (node in 1..12_000) graph.addEdge("N${node - 1}", "N$node")
        val beforeNodes = graph.nodes()
        val beforeEdges = graph.edges()
        expect(graph.isBipartite()).toBeTrue()
        expect(graph.nodes()).toBe(beforeNodes)
        expect(graph.edges()).toBe(beforeEdges)
    }
}
