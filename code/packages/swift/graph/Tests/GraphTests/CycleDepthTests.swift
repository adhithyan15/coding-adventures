import XCTest
@testable import Graph

private struct ModelEdge: Hashable {
    let a: Int
    let b: Int
    init(_ left: Int, _ right: Int) {
        a = min(left, right)
        b = max(left, right)
    }
}

private func modelCycle(_ nodes: Set<Int>, _ edges: Set<ModelEdge>) -> Bool {
    var parent = Dictionary(uniqueKeysWithValues: nodes.map { ($0, $0) })
    func root(_ node: Int) -> Int {
        var cursor = node
        while parent[cursor] != cursor { cursor = parent[cursor]! }
        return cursor
    }
    for edge in edges.sorted(by: { ($0.a, $0.b) < ($1.a, $1.b) }) {
        if edge.a == edge.b { return true }
        let left = root(edge.a), right = root(edge.b)
        if left == right { return true }
        parent[right] = left
    }
    return false
}

final class CycleDepthTests: XCTestCase {
    private func accepts(_ actual: Bool, _ expected: Bool) -> Bool { actual == expected }

    private func check(_ graph: Graph, nodes: Set<Int>, edges: Set<ModelEdge>, context: String) {
        let beforeNodes = graph.nodes()
        let beforeEdges = graph.edges().map { "\($0.0)|\($0.1)|\($0.2.bitPattern)" }
        let actual = hasCycle(graph)
        XCTAssertTrue(accepts(actual, modelCycle(nodes, edges)), context)
        XCTAssertEqual(graph.nodes(), beforeNodes, context)
        XCTAssertEqual(graph.edges().map { "\($0.0)|\($0.1)|\($0.2.bitPattern)" }, beforeEdges, context)
    }

    func testTargetedMutationsAndWeights() throws {
        for repr in GraphRepr.allCases {
            var graph = Graph(repr: repr)
            check(graph, nodes: [], edges: [], context: "empty \(repr)")
            graph.addNode("0")
            check(graph, nodes: [0], edges: [], context: "isolate \(repr)")
            graph.addEdge("0", "1", weight: 0)
            check(graph, nodes: [0, 1], edges: [ModelEdge(0, 1)], context: "zero tree \(repr)")
            graph.addEdge("2", "2", weight: 0)
            check(graph, nodes: [0, 1, 2], edges: [ModelEdge(0, 1), ModelEdge(2, 2)], context: "loop \(repr)")
            try graph.removeEdge("2", "2")
            graph.addEdge("1", "2")
            graph.addEdge("0", "2")
            check(graph, nodes: [0, 1, 2], edges: [ModelEdge(0, 1), ModelEdge(1, 2), ModelEdge(0, 2)], context: "triangle \(repr)")
            try graph.removeEdge("0", "2")
            check(graph, nodes: [0, 1, 2], edges: [ModelEdge(0, 1), ModelEdge(1, 2)], context: "broken \(repr)")
            graph.addEdge("0", "2")
            XCTAssertTrue(hasCycle(graph))
        }
    }

    func testFiniteIndependentOracleAndWrongResultMutant() {
        for repr in GraphRepr.allCases {
            for count in 0...4 {
                let nodes = Set(0..<count)
                let candidates = (0..<count).flatMap { a in (a..<count).map { ModelEdge(a, $0) } }
                for mask in 0..<(1 << candidates.count) {
                    var graph = Graph(repr: repr)
                    for node in nodes { graph.addNode(String(node)) }
                    var edges = Set<ModelEdge>()
                    for (index, edge) in candidates.enumerated() where mask & (1 << index) != 0 {
                        edges.insert(edge)
                        graph.addEdge(String(edge.a), String(edge.b), weight: edge.a.isMultiple(of: 2) ? 0 : 1)
                    }
                    check(graph, nodes: nodes, edges: edges, context: "finite \(repr) n=\(count) mask=\(mask)")
                }
            }
        }
        XCTAssertFalse(accepts(false, modelCycle([0, 1, 2], [ModelEdge(0, 1), ModelEdge(1, 2), ModelEdge(0, 2)])))
    }

    func testSeededReplayMutations() throws {
        for repr in GraphRepr.allCases {
            for history in 0..<64 {
                var state = UInt64(0xC1C1_E202_1234_5678) &+ UInt64(history)
                func next() -> Int {
                    state = state &* 6364136223846793005 &+ 1442695040888963407
                    return Int((state >> 32) % 4)
                }
                var graph = Graph(repr: repr)
                var nodes = Set<Int>(), edges = Set<ModelEdge>()
                for step in 0..<32 {
                    let a = next(), b = next()
                    switch next() {
                    case 0:
                        nodes.insert(a); graph.addNode(String(a))
                    case 1:
                        if nodes.contains(a) {
                            try graph.removeNode(String(a)); nodes.remove(a)
                            edges = edges.filter { $0.a != a && $0.b != a }
                        }
                    case 2:
                        graph.addEdge(String(a), String(b), weight: next().isMultiple(of: 2) ? 0 : 1)
                        nodes.insert(a); nodes.insert(b); edges.insert(ModelEdge(a, b))
                    default:
                        let edge = ModelEdge(a, b)
                        if edges.contains(edge) {
                            try graph.removeEdge(String(a), String(b)); edges.remove(edge)
                        }
                    }
                    check(graph, nodes: nodes, edges: edges, context: "seed C1C1E20212345678 repr \(repr) history \(history) step \(step)")
                }
            }
        }
    }

    func testDeepPath() {
        for (repr, count) in [(GraphRepr.adjacencyList, 12_001), (.adjacencyMatrix, 256)] {
            var graph = Graph(repr: repr)
            for node in 0..<(count - 1) { graph.addEdge(String(node), String(node + 1), weight: 0) }
            XCTAssertFalse(hasCycle(graph), "deep tree \(repr)")
            graph.addEdge("0", String(count - 1))
            XCTAssertTrue(hasCycle(graph), "deep cycle \(repr)")
        }
    }
}
