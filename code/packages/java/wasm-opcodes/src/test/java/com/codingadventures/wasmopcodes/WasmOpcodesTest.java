package com.codingadventures.wasmopcodes;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

class WasmOpcodesTest {
    static void register(Suite suite) {
        suite.add("exposesVersion", ctx -> {
            expect(WasmOpcodes.VERSION).toBe("0.1.0");
            return Verdict.PASS;
        });

        suite.add("loadsFullOpcodeTable", ctx -> {
            expect(WasmOpcodes.OPCODES.size()).toBeGreaterThanOrEqual(172);
            expect(WasmOpcodes.OPCODES_BY_NAME.size()).toBe(WasmOpcodes.OPCODES.size());
            return Verdict.PASS;
        });

        suite.add("looksUpOpcodeByByte", ctx -> {
            WasmOpcodes.OpcodeInfo info = WasmOpcodes.getOpcode(0x6A);

            expect(info).toBeNotNull();
            expect(info.name()).toBe("i32.add");
            expect(info.category()).toBe("numeric_i32");
            expect(info.stackPop()).toBe(2);
            expect(info.stackPush()).toBe(1);
            return Verdict.PASS;
        });

        suite.add("looksUpOpcodeByName", ctx -> {
            WasmOpcodes.OpcodeInfo info = WasmOpcodes.getOpcodeByName("call_indirect");

            expect(info).toBeNotNull();
            expect(info.opcode()).toBe(0x11);
            expect(info.immediates()).toBe(List.of("typeidx", "tableidx"));
            return Verdict.PASS;
        });

        suite.add("returnsNullForUnknownOpcodeOrName", ctx -> {
            expect(WasmOpcodes.getOpcode(0x06)).toBeNull();
            expect(WasmOpcodes.getOpcode(0xFF)).toBeNull();
            expect(WasmOpcodes.getOpcodeByName("")).toBeNull();
            expect(WasmOpcodes.getOpcodeByName("i32.foo")).toBeNull();
            return Verdict.PASS;
        });

        suite.add("preservesImmediateAndCategoryMetadata", ctx -> {
            expect(WasmOpcodes.getOpcodeByName("i32.const").immediates()).toBe(List.of("i32"));
            expect(WasmOpcodes.getOpcodeByName("i32.store").immediates()).toBe(List.of("memarg"));
            expect(WasmOpcodes.getOpcode(0xBF).category()).toBe("conversion");
            expect(WasmOpcodes.getOpcodeByName("f64.sqrt").category()).toBe("numeric_f64");
            return Verdict.PASS;
        });
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }
}
