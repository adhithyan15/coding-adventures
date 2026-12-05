package com.codingadventures.wasmsimulator

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerWasmSimulatorTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

internal fun registerWasmSimulatorTests(suite: Suite) {
    suite.add("wasm_simulator/encodes_and_decodes_i32_const") {
        val encoded = encodeI32Const(42)
        val instruction = WasmDecoder().decode(encoded, 0)

        expect(instruction.mnemonic).toBe("i32.const")
        expect(instruction.operand).toBe(42)
        expect(instruction.size).toBe(5)
        Verdict.PASS
    }

    suite.add("wasm_simulator/runs_simple_addition_program") {
        val simulator = WasmSimulator(2)
        val program = assembleWasm(
            listOf(
                encodeI32Const(1),
                encodeI32Const(2),
                encodeI32Add(),
                encodeLocalSet(0),
                encodeEnd(),
            ),
        )

        val traces = simulator.run(program)

        expect(traces.size).toBe(5)
        expect(traces[2].stackAfter).toEqual(listOf(3))
        expect(simulator.locals[0]).toBe(3)
        expect(simulator.stack).toEqual(emptyList<Int>())
        expect(simulator.halted).toBeTrue()
        Verdict.PASS
    }

    suite.add("wasm_simulator/local_get_restores_stored_value") {
        val simulator = WasmSimulator(2)
        val program = assembleWasm(
            listOf(
                encodeI32Const(42),
                encodeLocalSet(1),
                encodeLocalGet(1),
                encodeEnd(),
            ),
        )

        simulator.load(program)
        simulator.step()
        simulator.step()
        val trace = simulator.step()

        expect(trace.stackAfter).toEqual(listOf(42))
        expect(simulator.locals[1]).toBe(42)
        Verdict.PASS
    }

    suite.add("wasm_simulator/throws_when_stepping_after_halt") {
        val simulator = WasmSimulator(1)
        simulator.run(assembleWasm(listOf(encodeEnd())))

        expectThrown {
            simulator.step()
        }.toThrow<IllegalStateException>()
        Verdict.PASS
    }
}
