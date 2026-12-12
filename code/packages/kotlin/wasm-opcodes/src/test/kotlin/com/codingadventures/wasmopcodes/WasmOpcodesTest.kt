package com.codingadventures.wasmopcodes

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerWasmOpcodesTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

internal fun registerWasmOpcodesTests(suite: Suite) {
    suite.add("wasm_opcodes/exposes_version") {
        expect(WasmOpcodes.VERSION).toBe("0.1.0")
        Verdict.PASS
    }

    suite.add("wasm_opcodes/loads_full_opcode_table") {
        expect(WasmOpcodes.OPCODES.size).toBeGreaterThanOrEqual(172)
        expect(WasmOpcodes.OPCODES_BY_NAME.size).toBe(WasmOpcodes.OPCODES.size)
        Verdict.PASS
    }

    suite.add("wasm_opcodes/looks_up_opcode_by_byte") {
        val info = WasmOpcodes.getOpcode(0x6A)

        expect(info?.name).toBe("i32.add")
        expect(info?.category).toBe("numeric_i32")
        expect(info?.stackPop).toBe(2)
        expect(info?.stackPush).toBe(1)
        Verdict.PASS
    }

    suite.add("wasm_opcodes/looks_up_opcode_by_name") {
        val info = WasmOpcodes.getOpcodeByName("call_indirect")

        expect(info?.opcode).toBe(0x11)
        expect(info?.immediates).toEqual(listOf("typeidx", "tableidx"))
        Verdict.PASS
    }

    suite.add("wasm_opcodes/returns_null_for_unknown_opcode_or_name") {
        expect(WasmOpcodes.getOpcode(0x06)).toBeNull()
        expect(WasmOpcodes.getOpcode(0xFF)).toBeNull()
        expect(WasmOpcodes.getOpcodeByName("")).toBeNull()
        expect(WasmOpcodes.getOpcodeByName("i32.foo")).toBeNull()
        Verdict.PASS
    }

    suite.add("wasm_opcodes/preserves_immediate_and_category_metadata") {
        expect(WasmOpcodes.getOpcodeByName("i32.const")?.immediates).toEqual(listOf("i32"))
        expect(WasmOpcodes.getOpcodeByName("i32.store")?.immediates).toEqual(listOf("memarg"))
        expect(WasmOpcodes.getOpcode(0xBF)?.category).toBe("conversion")
        expect(WasmOpcodes.getOpcodeByName("f64.sqrt")?.category).toBe("numeric_f64")
        Verdict.PASS
    }
}
