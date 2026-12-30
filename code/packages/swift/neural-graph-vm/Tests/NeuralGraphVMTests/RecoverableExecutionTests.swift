import Testing
@testable import NeuralGraphVM

private func expectMissingValue(_ call: () throws -> [String: Double], source: SourceLocation = #_sourceLocation) {
    do {
        let result = try call()
        Issue.record("Expected a missing-value error, got \(result)", sourceLocation: source)
    } catch NeuralGraphVMError.missingValue {
        return
    } catch {
        Issue.record("Expected a missing-value error, got \(error)", sourceLocation: source)
    }
}

private func forward(_ instructions: [NeuralBytecodeInstruction]) -> NeuralBytecodeModule {
    NeuralBytecodeModule(
        nodes: [],
        edges: [],
        functions: [.init(id: "forward", kind: "forward", instructions: instructions)]
    )
}

@Suite("Recoverable Swift neural VM execution")
struct RecoverableExecutionTests {
    @Test(arguments: ["x0", "x1"])
    func retriedModelAfterMissingInput(omitted: String) throws {
        let model = try compileNeuralGraphToBytecode(tinyGraph())
        var input = ["x0": 4.0, "x1": 8.0]
        let completeInput = input
        input.removeValue(forKey: omitted)
        expectMissingValue { try runNeuralBytecodeForward(model, inputs: input) }
        #expect(try runNeuralBytecodeForward(model, inputs: completeInput) == ["prediction": 6])
    }

    @Test(arguments: ["MUL_LEFT", "MUL_RIGHT", "ADD", "ACTIVATE", "STORE_OUTPUT"])
    func undefinedRegisterHasNoPartialResult(operation: String) throws {
        let prefix: [NeuralBytecodeInstruction] = [
            .init(op: "LOAD_CONST", dst: "present", value: 3),
            .init(op: "STORE_OUTPUT", outputName: "earlier", input: "present"),
        ]
        let instruction: NeuralBytecodeInstruction
        switch operation {
        case "MUL_LEFT":
            instruction = .init(op: "MUL", dst: "r", left: "missing", right: "present")
        case "MUL_RIGHT":
            instruction = .init(op: "MUL", dst: "r", left: "present", right: "missing")
        case "ADD":
            instruction = .init(op: "ADD", dst: "r", inputs: ["present", "missing"])
        case "ACTIVATE":
            instruction = .init(op: "ACTIVATE", dst: "r", input: "missing", activation: "tanh")
        default:
            instruction = .init(op: "STORE_OUTPUT", outputName: "later", input: "missing")
        }
        expectMissingValue { try runNeuralBytecodeForward(forward(prefix + [instruction]), inputs: [:]) }
        #expect(try runNeuralBytecodeForward(forward(prefix), inputs: [:]) == ["earlier": 3])
    }

    @Test func inputFailureDoesNotAffectNextInference() throws {
        let model = try compileNeuralGraphToBytecode(tinyGraph())
        var seed: UInt32 = 0x51574946
        func draw() -> Double {
            seed = seed &* 1_664_525 &+ 1_013_904_223
            return Double(Int(seed >> 24) - 128) / 4
        }
        for iteration in 0..<512 {
            let x0 = iteration == 0 ? -0.0 : draw()
            let x1 = draw()
            let fewer = iteration.isMultiple(of: 2) ? ["x0": x0] : ["x1": x1]
            expectMissingValue { try runNeuralBytecodeForward(model, inputs: fewer) }
            let output = try runNeuralBytecodeForward(model, inputs: ["x0": x0, "x1": x1])
            #expect(output["prediction"] == max(0, 0.25 * x0 + 0.75 * x1 - 1))
        }
    }

    @Test func rejectsRepeatedEdgeBeforeExecution() throws {
        let edge = NeuralBytecodeGraphEdge(id: "repeated", from: "x", to: "y", weight: 0)
        let function = NeuralBytecodeFunction(id: "forward", kind: "forward", instructions: [
            .init(op: "LOAD_EDGE_WEIGHT", dst: "weight", edgeId: edge.id),
            .init(op: "STORE_OUTPUT", outputName: "prediction", input: "weight"),
        ])
        let malformed = NeuralBytecodeModule(nodes: ["x", "y"], edges: [edge, edge], functions: [function])
        do {
            let result = try runNeuralBytecodeForward(malformed, inputs: [:])
            Issue.record("Expected a duplicate-edge error, got \(result)")
        } catch NeuralGraphVMError.duplicateEdge(let id) {
            #expect(id == edge.id)
        }
        let repaired = NeuralBytecodeModule(nodes: ["x", "y"], edges: [edge], functions: [function])
        #expect(try runNeuralBytecodeForward(repaired, inputs: [:]) == ["prediction": 0])
    }

    @Test func rejectsAnOmittedOperandName() {
        let model = forward([.init(op: "LOAD_INPUT", dst: "value")])
        expectMissingValue { try runNeuralBytecodeForward(model, inputs: ["value": 1]) }
    }

    @Test func retainsBytecodeDefaultsDuringRecovery() throws {
        let model = forward([
            .init(op: "LOAD_CONST", dst: "zero"),
            .init(op: "LOAD_EDGE_WEIGHT", dst: "one", edgeId: "legacy_default"),
            .init(op: "ACTIVATE", dst: "rectified", input: "zero"),
            .init(op: "ACTIVATE", dst: "identity", input: "one", activation: "linear"),
            .init(op: "ACTIVATE", dst: "tanh_zero", input: "rectified", activation: "tanh"),
            .init(op: "ADD", dst: "sum", inputs: ["identity", "tanh_zero"]),
            .init(op: "STORE_OUTPUT", input: "sum"),
        ])
        #expect(model.magic == "CANN")
        #expect(model.version == 0)
        #expect(try runNeuralBytecodeForward(model, inputs: [:]) == ["output": 1])
    }

    @Test func reportsMissingForwardAndUnsupportedOpcode() {
        let model = NeuralBytecodeModule(nodes: [], edges: [], functions: [])
        do {
            _ = try runNeuralBytecodeForward(model, inputs: [:])
            Issue.record("Expected a missing-forward error")
        } catch NeuralGraphVMError.missingForward {
            // The runner recognized that the module cannot be executed.
        } catch {
            Issue.record("Unexpected error: \(error)")
        }

        do {
            _ = try runNeuralBytecodeForward(forward([.init(op: "UNKNOWN_OPCODE")]), inputs: [:])
            Issue.record("Expected an unsupported-operation error")
        } catch NeuralGraphVMError.unsupportedOperation(let name) {
            #expect(name == "UNKNOWN_OPCODE")
        } catch {
            Issue.record("Unexpected error: \(error)")
        }
    }
}
