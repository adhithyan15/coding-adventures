package com.codingadventures.wasmleb128;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

class WasmLeb128Test {
    static void register(Suite suite) {
        suite.add("decodesUnsignedValues", ctx -> {
            WasmLeb128.UnsignedDecoding decoding = WasmLeb128.decodeUnsigned(
                    new byte[]{(byte) 0xE5, (byte) 0x8E, 0x26}
            );

            expect(decoding.value()).toBe(624485L);
            expect(decoding.bytesConsumed()).toBe(3);
            return Verdict.PASS;
        });

        suite.add("decodesSignedValues", ctx -> {
            WasmLeb128.SignedDecoding decoding = WasmLeb128.decodeSigned(new byte[]{0x7E});

            expect(decoding.value()).toBe(-2);
            expect(decoding.bytesConsumed()).toBe(1);
            return Verdict.PASS;
        });

        suite.add("encodesUnsignedAndSignedValues", ctx -> {
            expect(WasmLeb128.encodeUnsigned(624485))
                .toEqual(new byte[]{(byte) 0xE5, (byte) 0x8E, 0x26});
            expect(WasmLeb128.encodeSigned(-2)).toEqual(new byte[]{0x7E});
            return Verdict.PASS;
        });

        suite.add("rejectsUnterminatedSequence", ctx -> {
            expectThrown(() -> WasmLeb128.decodeUnsigned(new byte[]{(byte) 0x80, (byte) 0x80}))
                .toThrow(WasmLeb128.LEB128Error.class);
            return Verdict.PASS;
        });
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }
}
