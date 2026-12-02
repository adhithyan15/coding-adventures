package com.codingadventures.wasmsimulator;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

class WasmSimulatorTest {
    static void register(Suite suite) {
        suite.add("encodesAndDecodesI32Const", ctx -> {
            byte[] encoded = WasmSimulator.encodeI32Const(42);
            WasmSimulator.WasmInstruction instruction = new WasmSimulator.WasmDecoder().decode(encoded, 0);

            expect(instruction.mnemonic()).toBe("i32.const");
            expect(instruction.operand()).toBe(42);
            expect(instruction.size()).toBe(5);
            return Verdict.PASS;
        });

        suite.add("runsSimpleAdditionProgram", ctx -> {
            WasmSimulator simulator = new WasmSimulator(2);
            byte[] program = WasmSimulator.assembleWasm(
                    WasmSimulator.encodeI32Const(1),
                    WasmSimulator.encodeI32Const(2),
                    WasmSimulator.encodeI32Add(),
                    WasmSimulator.encodeLocalSet(0),
                    WasmSimulator.encodeEnd()
            );

            List<WasmSimulator.WasmStepTrace> traces = simulator.run(program);

            expect(traces.size()).toBe(5);
            expect(traces.get(2).stackAfter()).toBe(List.of(3));
            expect(simulator.locals().get(0)).toBe(3);
            expect(simulator.stack()).toBe(List.of());
            expect(simulator.halted()).toBe(true);
            return Verdict.PASS;
        });

        suite.add("localGetRestoresStoredValue", ctx -> {
            WasmSimulator simulator = new WasmSimulator(2);
            byte[] program = WasmSimulator.assembleWasm(
                    WasmSimulator.encodeI32Const(42),
                    WasmSimulator.encodeLocalSet(1),
                    WasmSimulator.encodeLocalGet(1),
                    WasmSimulator.encodeEnd()
            );

            simulator.load(program);
            simulator.step();
            simulator.step();
            WasmSimulator.WasmStepTrace trace = simulator.step();

            expect(trace.stackAfter()).toBe(List.of(42));
            expect(simulator.locals().get(1)).toBe(42);
            return Verdict.PASS;
        });

        suite.add("throwsWhenSteppingAfterHalt", ctx -> {
            WasmSimulator simulator = new WasmSimulator(1);
            simulator.run(WasmSimulator.assembleWasm(WasmSimulator.encodeEnd()));

            expectThrown(simulator::step).toThrow(IllegalStateException.class);
            return Verdict.PASS;
        });
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }
}
