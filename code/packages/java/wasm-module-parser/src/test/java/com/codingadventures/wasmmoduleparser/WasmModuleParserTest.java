package com.codingadventures.wasmmoduleparser;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

import com.codingadventures.wasmleb128.WasmLeb128;
import com.codingadventures.wasmtypes.WasmModule;
import com.codingadventures.wasmtypes.WasmTypes.ExternalKind;
import com.codingadventures.wasmtypes.WasmTypes.ValueType;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/**
 * Cases run on test-bootstrap's L0 runner (no JUnit).
 */
public final class WasmModuleParserTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        add(suite, "exposesVersion", WasmModuleParserTest::exposesVersion);
        add(suite, "parsesMinimalModule", WasmModuleParserTest::parsesMinimalModule);
        add(suite, "parsesTypeFunctionExportAndCodeSections", WasmModuleParserTest::parsesTypeFunctionExportAndCodeSections);
        add(suite, "parsesImportsMemoryGlobalsDataElementsStartAndCustomSection", WasmModuleParserTest::parsesImportsMemoryGlobalsDataElementsStartAndCustomSection);
        add(suite, "rejectsInvalidMagic", WasmModuleParserTest::rejectsInvalidMagic);
        add(suite, "rejectsTruncatedSectionPayload", WasmModuleParserTest::rejectsTruncatedSectionPayload);
        add(suite, "rejectsOutOfOrderSections", WasmModuleParserTest::rejectsOutOfOrderSections);
    }

    private static void add(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Throwable t) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "unexpected " + t);
            }
        });
    }

    /** Asserts the action throws {@code type} (or a subtype) and returns the exception. */
    private static <T extends Throwable> T thrown(Class<T> type, Expect.ThrowingRunnable action) {
        try {
            action.run();
        } catch (Throwable t) {
            expect(t).toBeInstanceOf(type);
            return type.cast(t);
        }
        throw new BootstrapAssertionError("expected " + type.getName() + " but nothing was thrown");
    }

    private static final byte[] WASM_HEADER = new byte[]{0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00};
    private static final int I32 = 0x7F;
    private static final int FUNCREF = 0x70;

    private static final WasmModuleParser parser = new WasmModuleParser();

    static void exposesVersion() {
        expect(WasmModuleParser.VERSION).toBe("0.1.0");
    }

    static void parsesMinimalModule() {
        WasmModule module = parser.parse(WASM_HEADER);

        expect(module.types.size()).toBe(0);
        expect(module.imports.size()).toBe(0);
        expect(module.functions.size()).toBe(0);
        expect(module.tables.size()).toBe(0);
        expect(module.memories.size()).toBe(0);
        expect(module.globals.size()).toBe(0);
        expect(module.exports.size()).toBe(0);
        expect(module.start).toBeNull();
        expect(module.elements.size()).toBe(0);
        expect(module.code.size()).toBe(0);
        expect(module.data.size()).toBe(0);
        expect(module.customs.size()).toBe(0);
    }

    static void parsesTypeFunctionExportAndCodeSections() {
        byte[] typeSection = makeSection(1, new byte[]{1, 0x60, 2, (byte) I32, (byte) I32, 1, (byte) I32});
        byte[] functionSection = makeSection(3, new byte[]{1, 0});
        byte[] exportSection = makeSection(7, concat(new byte[]{1}, makeString("main"), new byte[]{0x00, 0x00}));
        byte[] codeBody = new byte[]{1, 1, (byte) I32, 0x20, 0x00, 0x21, 0x02, 0x20, 0x02, 0x0B};
        byte[] codeSection = makeSection(10, concat(new byte[]{1}, encodeUnsigned(codeBody.length), codeBody));

        WasmModule module = parser.parse(makeWasm(typeSection, functionSection, exportSection, codeSection));

        expect(module.types.size()).toBe(1);
        expect(module.types.get(0).params()).toBe(Arrays.asList(ValueType.I32, ValueType.I32));
        expect(module.types.get(0).results()).toBe(Arrays.asList(ValueType.I32));
        expect(module.functions).toBe(Arrays.asList(0));
        expect(module.exports.size()).toBe(1);
        expect(module.exports.get(0).name()).toBe("main");
        expect(module.exports.get(0).kind()).toBe(ExternalKind.FUNCTION);
        expect(module.code.get(0).locals()).toBe(Arrays.asList(ValueType.I32));
        expect(module.code.get(0).code()).toEqual(new byte[]{0x20, 0x00, 0x21, 0x02, 0x20, 0x02, 0x0B});
    }

    static void parsesImportsMemoryGlobalsDataElementsStartAndCustomSection() {
        byte[] typeSection = makeSection(1, new byte[]{1, 0x60, 0, 0});
        byte[] importPayload = concat(
                new byte[]{1},
                makeString("env"),
                makeString("host_add"),
                new byte[]{0x00, 0x00}
        );
        byte[] memorySection = makeSection(5, new byte[]{1, 0x01, 0x01, 0x04});
        byte[] tableSection = makeSection(4, new byte[]{1, (byte) FUNCREF, 0x00, 0x05});
        byte[] globalSection = makeSection(6, new byte[]{1, (byte) I32, 0x00, 0x41, 0x2A, 0x0B});
        byte[] startSection = makeSection(8, new byte[]{0x01});
        byte[] elementSection = makeSection(9, new byte[]{1, 0x00, 0x41, 0x02, 0x0B, 0x02, 0x05, 0x06});
        byte[] dataSection = makeSection(11, concat(new byte[]{1, 0x00, 0x41, 0x03, 0x0B, 0x03}, "abc".getBytes(StandardCharsets.UTF_8)));
        byte[] customSection = makeSection(0, concat(makeString("name"), new byte[]{0x41, 0x42}));

        WasmModule module = parser.parse(makeWasm(
                typeSection,
                importPayload.length == 0 ? new byte[0] : makeSection(2, importPayload),
                tableSection,
                memorySection,
                globalSection,
                startSection,
                elementSection,
                dataSection,
                customSection
        ));

        expect(module.imports.size()).toBe(1);
        expect(module.imports.get(0).moduleName()).toBe("env");
        expect(module.imports.get(0).name()).toBe("host_add");
        expect(module.imports.get(0).kind()).toBe(ExternalKind.FUNCTION);
        expect(module.tables.size()).toBe(1);
        expect(module.tables.get(0).elementType()).toBe(FUNCREF);
        expect(module.memories.size()).toBe(1);
        expect(module.memories.get(0).limits().min()).toBe(1);
        expect(module.memories.get(0).limits().max()).toBe(Integer.valueOf(4));
        expect(module.globals.size()).toBe(1);
        expect(module.globals.get(0).globalType().valueType()).toBe(ValueType.I32);
        expect(module.start).toBe(Integer.valueOf(1));
        expect(module.elements.get(0).functionIndices()).toBe(Arrays.asList(5, 6));
        expect(module.data.get(0).data()).toEqual("abc".getBytes(StandardCharsets.UTF_8));
        expect(module.customs.size()).toBe(1);
        expect(module.customs.get(0).name()).toBe("name");
    }

    static void rejectsInvalidMagic() {
        WasmModuleParser.WasmParseError error = thrown(WasmModuleParser.WasmParseError.class, () -> parser.parse(new byte[]{0x01, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00}));

        expect(error.offset()).toBe(0);
    }

    static void rejectsTruncatedSectionPayload() {
        byte[] broken = concat(WASM_HEADER, new byte[]{0x01, 0x05, 0x01, 0x60});

        WasmModuleParser.WasmParseError error = thrown(WasmModuleParser.WasmParseError.class, () -> parser.parse(broken));

        expect(error.offset()).toBe(10);
    }

    static void rejectsOutOfOrderSections() {
        byte[] exportSection = makeSection(7, concat(new byte[]{1}, makeString("main"), new byte[]{0x00, 0x00}));
        byte[] typeSection = makeSection(1, new byte[]{1, 0x60, 0, 0});

        WasmModuleParser.WasmParseError error = thrown(WasmModuleParser.WasmParseError.class, () -> parser.parse(makeWasm(exportSection, typeSection)));

        expect(error.offset()).toBe(18);
    }

    private static byte[] makeWasm(byte[]... sections) {
        return concat(WASM_HEADER, concat(sections));
    }

    private static byte[] makeSection(int id, byte[] payload) {
        return concat(new byte[]{(byte) id}, encodeUnsigned(payload.length), payload);
    }

    private static byte[] makeString(String value) {
        byte[] encoded = value.getBytes(StandardCharsets.UTF_8);
        return concat(encodeUnsigned(encoded.length), encoded);
    }

    private static byte[] encodeUnsigned(int value) {
        return WasmLeb128.encodeUnsigned(value);
    }

    private static byte[] concat(byte[]... parts) {
        ByteArrayOutputStream output = new ByteArrayOutputStream();
        for (byte[] part : parts) {
            output.writeBytes(part);
        }
        return output.toByteArray();
    }
}
