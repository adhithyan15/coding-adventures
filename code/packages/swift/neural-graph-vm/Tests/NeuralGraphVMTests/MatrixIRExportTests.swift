import Foundation
import NeuralGraphVM
import NeuralNetwork
import XCTest

final class MatrixIRExportTests: XCTestCase {
    func testTypedRoundTripWithAliasesAndIndependentBranches() throws {
        let graph = createNeuralGraph()
        addInput(graph, node: "left", inputName: "primary")
        addInput(graph, node: "right", inputName: "primary")
        addInput(graph, node: "side", inputName: "secondary")
        addConstant(graph, node: "negative-zero", value: -0.0)
        graph.addNode("missing-constant", properties: ["nn.op": .string("constant")])
        addWeightedSum(graph, node: "sum", inputs: [
            WeightedInput(from: "left", weight: 0.5, edgeId: "a"),
            WeightedInput(from: "right", weight: 0.5, edgeId: "b"),
            WeightedInput(from: "side", weight: -2, edgeId: "c"),
        ])
        graph.addNode("default-relu", properties: ["nn.op": .string("activation")])
        graph.addEdge(from: "sum", to: "default-relu")
        addActivation(graph, node: "tanh", input: "sum", activation: "tanh")
        addActivation(graph, node: "identity", input: "negative-zero", activation: "none")
        addOutput(graph, node: "relu-out", input: "default-relu", outputName: "relu")
        addOutput(graph, node: "relu-out-alias", input: "default-relu", outputName: "relu-alias")
        addOutput(graph, node: "tanh-out", input: "tanh", outputName: "tanh")
        addOutput(graph, node: "zero-out", input: "identity", outputName: "signed-zero")
        addOutput(graph, node: "default-zero-out", input: "missing-constant")

        let exported = try exportNeuralGraphToMatrixIRJSON(graph, batchSize: 3)
        let decoded = try JSONDecoder().decode(WireGraph.self, from: exported.graphJSON)
        XCTAssertEqual(decoded.version, 1)
        XCTAssertEqual(exported.inputNames, ["primary", "secondary"])
        // An earlier compiled constant must not split the runtime input ID block.
        XCTAssertEqual(decoded.inputs, [0, 1])
        XCTAssertEqual(Set(exported.outputNames), ["relu", "relu-alias", "tanh", "signed-zero", "default-zero-out"])
        let outputs = Dictionary(uniqueKeysWithValues: zip(exported.outputNames, decoded.outputs))
        XCTAssertEqual(outputs["relu"], outputs["relu-alias"])
        XCTAssertNotEqual(outputs["relu"], outputs["tanh"])
        XCTAssertEqual(decoded.tensors.map(\.id), Array(decoded.tensors.indices))
        XCTAssertTrue(decoded.tensors.allSatisfy { $0.dtype == "f32" && $0.shape == [3, 1] })
        XCTAssertTrue(decoded.constants.allSatisfy { $0.bytesHex.count == 24 })
        XCTAssertTrue(decoded.constants.contains { $0.bytesHex == "000000800000008000000080" })
        XCTAssertTrue(decoded.constants.contains { $0.bytesHex == "000000000000000000000000" })

        let evaluated = try evaluate(decoded, inputs: [[3, -1, 0.5], [1, 1, -2]])
        let columns = Dictionary(uniqueKeysWithValues: zip(exported.outputNames, evaluated))
        XCTAssertEqual(columns["relu"], [1, 0, 4.5])
        XCTAssertEqual(columns["relu-alias"], [1, 0, 4.5])
        XCTAssertEqual(columns["signed-zero"]?.map(\.bitPattern), [0x8000_0000, 0x8000_0000, 0x8000_0000])
        let tanh = try XCTUnwrap(columns["tanh"])
        for (actual, expected) in zip(tanh, [1.0, -3, 4.5].map(Foundation.tanh)) {
            XCTAssertEqual(Double(actual), expected, accuracy: 0.000_000_1)
        }
        XCTAssertEqual(try exportNeuralGraphToMatrixIRJSON(graph, batchSize: 3).graphJSON, exported.graphJSON)
        graph.addNode("cycle")
        graph.addEdge(from: "cycle", to: "cycle")
        XCTAssertThrowsError(try exportNeuralGraphToMatrixIRJSON(graph, batchSize: 3))
        XCTAssertEqual(try JSONDecoder().decode(WireGraph.self, from: exported.graphJSON).outputs, decoded.outputs)
    }

    func testFoldKeepsCompilerEdgeOrderAndStartsAtPositiveZero() throws {
        let graph = createNeuralGraph()
        addInput(graph, node: "x")
        addConstant(graph, node: "negative-zero", value: -0.0)
        addWeightedSum(graph, node: "sum", inputs: [
            WeightedInput(from: "x", weight: 1e20, edgeId: "a"),
            WeightedInput(from: "x", weight: 1, edgeId: "c"),
            WeightedInput(from: "x", weight: -1e20, edgeId: "b"),
        ])
        addWeightedSum(graph, node: "zero-seeded", inputs: [
            WeightedInput(from: "negative-zero", weight: 1, edgeId: "d"),
        ])
        addOutput(graph, node: "sum-out", input: "sum")
        addOutput(graph, node: "zero-out", input: "zero-seeded")

        let exported = try exportNeuralGraphToMatrixIRJSON(graph)
        let decoded = try JSONDecoder().decode(WireGraph.self, from: exported.graphJSON)
        let rows = try evaluate(decoded, inputs: [[1]])
        let byName = Dictionary(uniqueKeysWithValues: zip(exported.outputNames, rows))
        XCTAssertEqual(byName["sum-out"], [1])
        XCTAssertEqual(byName["zero-out"]?.map(\.bitPattern), [0])
        XCTAssertEqual(decoded.ops.filter { $0.kind == "Add" }.count, 4)
    }

    func testRepeatedOutputNameKeepsFirstPositionAndFinalValue() throws {
        let shadow = createNeuralGraph()
        addConstant(shadow, node: "first", value: 1)
        addConstant(shadow, node: "second", value: 2)
        addOutput(shadow, node: "a", input: "first", outputName: "retained")
        addOutput(shadow, node: "b", input: "first", outputName: "other")
        addOutput(shadow, node: "c", input: "second", outputName: "retained")
        let exported = try exportNeuralGraphToMatrixIRJSON(shadow)
        let decoded = try JSONDecoder().decode(WireGraph.self, from: exported.graphJSON)
        XCTAssertEqual(exported.outputNames, ["retained", "other"])
        XCTAssertEqual(try evaluate(decoded, inputs: []), [[2], [1]])
    }

    func testShapeLimitsAllowExactLargestGraphAndRejectOneMore() throws {
        let graph = createNeuralGraph()
        addInput(graph, node: "x")
        for index in 0..<125 {
            addConstant(graph, node: "constant-\(index)", value: 1)
        }
        addWeightedSum(graph, node: "sum", inputs: (0..<511).map { _ in WeightedInput(from: "x", weight: 1) })
        addOutput(graph, node: "output", input: "sum")
        XCTAssertEqual(graph.nodes.count, 128)
        XCTAssertEqual(graph.edges.count, 512)
        let export = try exportNeuralGraphToMatrixIRJSON(graph, batchSize: 16)
        let decoded = try JSONDecoder().decode(WireGraph.self, from: export.graphJSON)
        XCTAssertTrue(decoded.tensors.allSatisfy { $0.shape == [16, 1] })
        XCTAssertEqual(try evaluate(decoded, inputs: [Array(repeating: 0.25, count: 16)]), [Array(repeating: 127.75, count: 16)])

        for invalidBatch in [Int.min, 0, 17, Int.max] {
            XCTAssertThrowsError(try exportNeuralGraphToMatrixIRJSON(graph, batchSize: invalidBatch)) {
                XCTAssertEqual($0 as? NeuralMatrixIRExportError, .invalidBatchSize(invalidBatch))
            }
        }
        graph.addEdge(from: "x", to: "sum")
        XCTAssertThrowsError(try exportNeuralGraphToMatrixIRJSON(graph)) {
            XCTAssertEqual($0 as? NeuralMatrixIRExportError, .graphLimitExceeded)
        }

        let oversized = createNeuralGraph()
        for index in 0..<129 {
            oversized.addNode("node-\(index)")
        }
        XCTAssertThrowsError(try exportNeuralGraphToMatrixIRJSON(oversized)) {
            XCTAssertEqual($0 as? NeuralMatrixIRExportError, .graphLimitExceeded)
        }
    }

    func testRefusesUnsupportedAndMalformedSource() throws {
        let unsupported = createNeuralGraph()
        addInput(unsupported, node: "x")
        addActivation(unsupported, node: "sigmoid", input: "x", activation: "sigmoid")
        addOutput(unsupported, node: "y", input: "sigmoid")
        XCTAssertThrowsError(try exportNeuralGraphToMatrixIRJSON(unsupported)) {
            XCTAssertEqual($0 as? NeuralMatrixIRExportError, .unsupportedActivation("sigmoid"))
        }

        let malformed = createNeuralGraph()
        malformed.addNode("orphan", properties: ["nn.op": .string("activation")])
        XCTAssertThrowsError(try exportNeuralGraphToMatrixIRJSON(malformed))
        let unknown = createNeuralGraph()
        unknown.addNode("operation", properties: ["nn.op": .string("test-unknown")])
        XCTAssertThrowsError(try exportNeuralGraphToMatrixIRJSON(unknown))

        let duplicate = createNeuralGraph()
        addInput(duplicate, node: "x")
        addWeightedSum(duplicate, node: "sum", inputs: [
            WeightedInput(from: "x", weight: 1, edgeId: "duplicate"),
            WeightedInput(from: "x", weight: 2, edgeId: "duplicate"),
        ])
        addOutput(duplicate, node: "output", input: "sum")
        XCTAssertThrowsError(try exportNeuralGraphToMatrixIRJSON(duplicate)) {
            XCTAssertEqual($0 as? NeuralMatrixIRExportError, .duplicateEdgeID("duplicate"))
        }

        XCTAssertThrowsError(try exportNeuralGraphToMatrixIRJSON(createNeuralGraph())) {
            XCTAssertEqual($0 as? NeuralMatrixIRExportError, .missingOutput)
        }
    }

    func testLiteralAndUTF8LimitsBeforeEncoding() throws {
        for literal in [Double.nan, .infinity, -.infinity, .greatestFiniteMagnitude] {
            let badConstant = createNeuralGraph()
            badConstant.addNode("literal", properties: ["nn.op": .string("constant"), "nn.value": .number(literal)])
            addOutput(badConstant, node: "y", input: "literal")
            XCTAssertThrowsError(try exportNeuralGraphToMatrixIRJSON(badConstant)) {
                XCTAssertEqual($0 as? NeuralMatrixIRExportError, .nonFiniteLiteral)
            }
            let badEdge = createNeuralGraph()
            addInput(badEdge, node: "x")
            addWeightedSum(badEdge, node: "sum", inputs: [WeightedInput(from: "x", weight: literal)])
            addOutput(badEdge, node: "y", input: "sum")
            XCTAssertThrowsError(try exportNeuralGraphToMatrixIRJSON(badEdge)) {
                XCTAssertEqual($0 as? NeuralMatrixIRExportError, .nonFiniteLiteral)
            }
        }
        let bound = String(repeating: "é", count: 64)
        let validated = createNeuralGraph()
        addInput(validated, node: "x", inputName: bound)
        addOutput(validated, node: "y", input: "x", outputName: bound)
        let exported = try exportNeuralGraphToMatrixIRJSON(validated)
        XCTAssertEqual(exported.inputNames, [bound])
        XCTAssertEqual(exported.outputNames, [bound])

        let over = bound + "a"
        for graph in [
            makeIdentity(inputNode: over, inputName: "x", outputName: "y", edgeId: "e"),
            makeIdentity(inputNode: "n", inputName: over, outputName: "y", edgeId: "e"),
            makeIdentity(inputNode: "n", inputName: "x", outputName: over, edgeId: "e"),
            makeIdentity(inputNode: "n", inputName: "x", outputName: "y", edgeId: over),
        ] {
            XCTAssertThrowsError(try exportNeuralGraphToMatrixIRJSON(graph)) {
                XCTAssertEqual($0 as? NeuralMatrixIRExportError, .nameTooLong)
            }
        }
    }

    func testLiteralNarrowingPreservesRepresentableBitsAndAllowsUnderflow() throws {
        let graph = createNeuralGraph()
        let cases: [(name: String, source: Double, bits: UInt32)] = [
            ("rounded", 0.25.nextUp, 0x3e80_0000),
            ("tiny", Double(Float.leastNonzeroMagnitude), 1),
            ("underflow", -Double.leastNonzeroMagnitude, 0x8000_0000),
        ]
        for item in cases {
            addConstant(graph, node: item.name, value: item.source)
            addOutput(graph, node: "\(item.name)-out", input: item.name, outputName: item.name)
        }
        let exported = try exportNeuralGraphToMatrixIRJSON(graph)
        let decoded = try JSONDecoder().decode(WireGraph.self, from: exported.graphJSON)
        let bits = try evaluate(decoded, inputs: []).map { $0.map(\.bitPattern) }
        let byName = Dictionary(uniqueKeysWithValues: zip(exported.outputNames, bits))
        for item in cases {
            XCTAssertEqual(byName[item.name], [item.bits])
        }
    }

    private func makeIdentity(inputNode: String, inputName: String, outputName: String, edgeId: String) -> NeuralGraph {
        let graph = createNeuralGraph()
        addInput(graph, node: inputNode, inputName: inputName)
        addOutput(graph, node: "out-node", input: inputNode, outputName: outputName, edgeId: edgeId)
        return graph
    }
}

private struct WireGraph: Decodable {
    let version: Int
    let tensors: [WireTensor]
    let inputs: [Int]
    let outputs: [Int]
    let constants: [WireConstant]
    let ops: [WireOperation]

    enum CodingKeys: String, CodingKey {
        case version = "matrix_ir_version"
        case tensors, inputs, outputs, constants, ops
    }
}

private struct WireTensor: Decodable {
    let id: Int
    let dtype: String
    let shape: [Int]
}

private struct WireConstant: Decodable {
    let tensorID: Int
    let bytesHex: String

    enum CodingKeys: String, CodingKey {
        case tensorID = "tensor_id"
        case bytesHex = "bytes_hex"
    }
}

private struct WireOperation: Decodable {
    let kind: String
    let output: Int
    let lhs: Int?
    let rhs: Int?
    let input: Int?
}

/// Interpret only the emitted numeric wire, independently of the graph compiler.
private func evaluate(_ graph: WireGraph, inputs: [[Float]]) throws -> [[Float]] {
    XCTAssertEqual(graph.inputs.count, inputs.count)
    var values = Dictionary(uniqueKeysWithValues: zip(graph.inputs, inputs))
    for constant in graph.constants {
        let bytes = Array(constant.bytesHex.utf8)
        values[constant.tensorID] = try stride(from: 0, to: bytes.count, by: 8).map { word in
            var bits: UInt32 = 0
            for byte in 0..<4 {
                let index = word + 2 * byte
                let hex = String(decoding: bytes[index..<index + 2], as: UTF8.self)
                bits |= try XCTUnwrap(UInt32(hex, radix: 16)) << (8 * byte)
            }
            return Float(bitPattern: bits)
        }
    }
    for op in graph.ops {
        if op.kind == "Tanh" {
            let input = try XCTUnwrap(op.input)
            values[op.output] = try XCTUnwrap(values[input]).map { Float(Foundation.tanh(Double($0))) }
        } else {
            let left = try XCTUnwrap(op.lhs)
            let right = try XCTUnwrap(op.rhs)
            let lhs = try XCTUnwrap(values[left])
            let rhs = try XCTUnwrap(values[right])
            XCTAssertEqual(lhs.count, rhs.count)
            values[op.output] = try zip(lhs, rhs).map { a, b in
                switch op.kind {
                case "Add": return a + b
                case "Mul": return a * b
                case "Max": return max(a, b)
                default: throw UnexpectedOperation()
                }
            }
        }
    }
    return try graph.outputs.map { try XCTUnwrap(values[$0]) }
}

private struct UnexpectedOperation: Error {}
