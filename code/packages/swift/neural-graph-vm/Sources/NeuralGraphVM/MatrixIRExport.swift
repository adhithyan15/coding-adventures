import Foundation
import NeuralNetwork

/// A detached MatrixIR JSON graph and its positional caller bindings.
public struct NeuralMatrixIRExport: Equatable, Sendable {
    public let graphJSON: Data
    public let inputNames: [String]
    public let outputNames: [String]
}

public enum NeuralMatrixIRExportError: Error, Equatable {
    case invalidBatchSize(Int)
    case graphLimitExceeded
    case nameTooLong
    case duplicateEdgeID(String)
    case nonFiniteLiteral
    case unsupportedActivation(String)
    case missingOutput
    case invalidBytecode
}

/// Export the scalar F32 subset as one column per named binding.
/// The caller excludes concurrent graph mutation and selects the executor.
public func exportNeuralGraphToMatrixIRJSON(
    _ graph: NeuralGraph,
    batchSize: Int = 1
) throws -> NeuralMatrixIRExport {
    guard (1...16).contains(batchSize) else {
        throw NeuralMatrixIRExportError.invalidBatchSize(batchSize)
    }
    let nodes = graph.nodes
    let edges = graph.edges
    guard nodes.count <= 128 && edges.count <= 512 else {
        throw NeuralMatrixIRExportError.graphLimitExceeded
    }
    for node in nodes {
        try validateName(node)
    }
    var weights: [String: Double] = [:]
    for edge in edges {
        try validateName(edge.id)
        guard weights.updateValue(edge.weight, forKey: edge.id) == nil else {
            throw NeuralMatrixIRExportError.duplicateEdgeID(edge.id)
        }
    }

    let module = try compileNeuralGraphToBytecode(graph)
    guard let forward = module.functions.first(where: { $0.kind == "forward" }) else {
        throw NeuralMatrixIRExportError.invalidBytecode
    }

    var builder = MatrixIRJSONBuilder(shape: [batchSize, 1])
    var registers: [String: Int] = [:]

    // MatrixIR reserves the first contiguous tensor IDs for runtime inputs.
    // Register them before the forward stream introduces literals or results.
    for instruction in forward.instructions where instruction.op == "LOAD_INPUT" {
        guard let name = instruction.inputName, let destination = instruction.dst else {
            throw NeuralMatrixIRExportError.invalidBytecode
        }
        try validateName(name)
        registers[destination] = builder.addInput(name)
    }

    for instruction in forward.instructions {
        if instruction.op == "LOAD_INPUT" {
            continue
        }
        if instruction.op == "STORE_OUTPUT" {
            let name = instruction.outputName ?? "output"
            try validateName(name)
            builder.storeOutput(name, tensor: try resolve(instruction.input, in: registers))
            continue
        }

        guard let destination = instruction.dst else {
            throw NeuralMatrixIRExportError.invalidBytecode
        }
        let result: Int
        switch instruction.op {
        case "LOAD_CONST":
            result = try builder.addLiteral(instruction.value ?? 0)
        case "LOAD_EDGE_WEIGHT":
            guard let edgeID = instruction.edgeId, let weight = weights[edgeID] else {
                throw NeuralMatrixIRExportError.invalidBytecode
            }
            result = try builder.addLiteral(weight)
        case "MUL":
            let lhs = try resolve(instruction.left, in: registers)
            let rhs = try resolve(instruction.right, in: registers)
            result = builder.addBinary("Mul", lhs, rhs)
        case "ADD":
            // Start at +0 even for one term. The scalar VM does the same.
            var accumulated = try builder.addLiteral(0)
            for term in instruction.inputs {
                accumulated = builder.addBinary("Add", accumulated, try resolve(term, in: registers))
            }
            result = accumulated
        case "ACTIVATE":
            let value = try resolve(instruction.input, in: registers)
            switch instruction.activation ?? "relu" {
            case "tanh":
                result = builder.addTanh(value)
            case "relu":
                let zero = try builder.addLiteral(0)
                result = builder.addBinary("Max", value, zero)
            case "none":
                result = value
            case let activation:
                throw NeuralMatrixIRExportError.unsupportedActivation(activation)
            }
        default:
            throw NeuralMatrixIRExportError.invalidBytecode
        }
        registers[destination] = result
    }
    return try builder.finish()
}

private func validateName(_ name: String) throws {
    guard name.utf8.prefix(129).count <= 128 else {
        throw NeuralMatrixIRExportError.nameTooLong
    }
}

private func resolve(_ register: String?, in registers: [String: Int]) throws -> Int {
    guard let register, let tensor = registers[register] else {
        throw NeuralMatrixIRExportError.invalidBytecode
    }
    return tensor
}

/// The wire itself has numeric tensor IDs and no language-specific metadata.
private struct MatrixIRJSONBuilder {
    let shape: [Int]
    private var graph = WireGraph()
    private var inputNames: [String] = []
    private var outputNames: [String] = []
    private var inputIDs: [String: Int] = [:]
    private var outputPositions: [String: Int] = [:]
    private var literalIDs: [UInt32: Int] = [:]

    init(shape: [Int]) {
        self.shape = shape
    }

    mutating func addInput(_ name: String) -> Int {
        if let existing = inputIDs[name] {
            return existing
        }
        let tensor = addTensor()
        inputIDs[name] = tensor
        inputNames.append(name)
        graph.inputs.append(tensor)
        return tensor
    }

    mutating func storeOutput(_ name: String, tensor: Int) {
        if let position = outputPositions[name] {
            graph.outputs[position] = tensor
        } else {
            outputPositions[name] = graph.outputs.count
            outputNames.append(name)
            graph.outputs.append(tensor)
        }
    }

    mutating func addLiteral(_ value: Double) throws -> Int {
        let narrowed = Float(value)
        guard narrowed.isFinite else {
            throw NeuralMatrixIRExportError.nonFiniteLiteral
        }
        let bits = narrowed.bitPattern
        if let existing = literalIDs[bits] {
            return existing
        }
        let tensor = addTensor()
        literalIDs[bits] = tensor
        graph.constants.append(.init(
            tensorID: tensor,
            shape: shape,
            bytesHex: String(repeating: littleEndianHex(bits), count: shape[0])
        ))
        return tensor
    }

    mutating func addBinary(_ kind: String, _ lhs: Int, _ rhs: Int) -> Int {
        let tensor = addTensor()
        graph.ops.append(.init(kind: kind, output: tensor, lhs: lhs, rhs: rhs))
        return tensor
    }

    mutating func addTanh(_ input: Int) -> Int {
        let tensor = addTensor()
        graph.ops.append(.init(kind: "Tanh", output: tensor, input: input))
        return tensor
    }

    func finish() throws -> NeuralMatrixIRExport {
        guard !outputNames.isEmpty else {
            throw NeuralMatrixIRExportError.missingOutput
        }
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        return try NeuralMatrixIRExport(
            graphJSON: encoder.encode(graph),
            inputNames: inputNames,
            outputNames: outputNames
        )
    }

    private mutating func addTensor() -> Int {
        let id = graph.tensors.count
        graph.tensors.append(.init(id: id, shape: shape))
        return id
    }
}

private let hexadecimalDigits = Array("0123456789abcdef".utf8)

private func littleEndianHex(_ bits: UInt32) -> String {
    let encoded = (0..<4).flatMap { byte in
        let value = UInt8(truncatingIfNeeded: bits >> (8 * byte))
        return [hexadecimalDigits[Int(value >> 4)], hexadecimalDigits[Int(value & 0x0f)]]
    }
    return String(decoding: encoded, as: UTF8.self)
}

private struct WireGraph: Encodable {
    let version = 1
    var tensors: [WireTensor] = []
    var inputs: [Int] = []
    var outputs: [Int] = []
    var ops: [WireOperation] = []
    var constants: [WireConstant] = []

    enum CodingKeys: String, CodingKey {
        case version = "matrix_ir_version"
        case tensors, inputs, outputs, ops, constants
    }
}

private struct WireTensor: Encodable {
    let id: Int
    let dtype = "f32"
    let shape: [Int]
}

private struct WireConstant: Encodable {
    let tensorID: Int
    let dtype = "f32"
    let shape: [Int]
    let bytesHex: String

    enum CodingKeys: String, CodingKey {
        case tensorID = "tensor_id"
        case dtype, shape
        case bytesHex = "bytes_hex"
    }
}

private struct WireOperation: Encodable {
    let kind: String
    let output: Int
    var lhs: Int? = nil
    var rhs: Int? = nil
    var input: Int? = nil
}
