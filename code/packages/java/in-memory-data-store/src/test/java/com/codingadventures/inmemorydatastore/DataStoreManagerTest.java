package com.codingadventures.inmemorydatastore;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

import com.codingadventures.respprotocol.RespCodec;
import com.codingadventures.respprotocol.RespValue;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/**
 * Cases run on test-bootstrap's L0 runner (no JUnit).
 */
public final class DataStoreManagerTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        add(suite, "executesRespCommandsEndToEnd", DataStoreManagerTest::executesRespCommandsEndToEnd);
        add(suite, "replaysAofAcrossRestart", DataStoreManagerTest::replaysAofAcrossRestart);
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

    /** Asserts the runtime type and returns the value narrowed to it. */
    private static <T> T instanceOf(Class<T> type, Object value) {
        expect(value).toBeInstanceOf(type);
        return type.cast(value);
    }

    static void executesRespCommandsEndToEnd() {
        DataStoreManager manager = new DataStoreManager();
        byte[] setResponse = manager.executeRespBytes(RespCodec.encode(new RespValue.ArrayValue(List.of(
                new RespValue.BulkString("SET".getBytes(StandardCharsets.UTF_8)),
                new RespValue.BulkString("alpha".getBytes(StandardCharsets.UTF_8)),
                new RespValue.BulkString("1".getBytes(StandardCharsets.UTF_8))
        ))));
        instanceOf(RespValue.SimpleString.class, RespCodec.decode(setResponse).value());

        byte[] getResponse = manager.executeRespBytes(RespCodec.encode(new RespValue.ArrayValue(List.of(
                new RespValue.BulkString("GET".getBytes(StandardCharsets.UTF_8)),
                new RespValue.BulkString("alpha".getBytes(StandardCharsets.UTF_8))
        ))));
        RespValue.BulkString bulk = (RespValue.BulkString) RespCodec.decode(getResponse).value();
        expect(new String(bulk.value(), StandardCharsets.UTF_8)).toBe("1");
    }

    /** Gives the replay case a scratch directory and removes it afterwards. */
    static void replaysAofAcrossRestart() throws IOException {
        Path tempDir = Files.createTempDirectory("data-store-manager-test");
        try {
            replaysAofAcrossRestartIn(tempDir);
        } finally {
            try (var entries = Files.walk(tempDir)) {
                for (Path entry : entries.sorted(java.util.Comparator.reverseOrder()).toList()) {
                    Files.deleteIfExists(entry);
                }
            }
        }
    }

    private static void replaysAofAcrossRestartIn(Path tempDir) throws IOException {
        Path aofPath = tempDir.resolve("appendonly.aof");
        try (DataStoreManager manager = new DataStoreManager(aofPath)) {
            instanceOf(RespValue.SimpleString.class, decode(manager.executeRespBytes(command("SET", "persistent", "yes"))));
            expect(((RespValue.IntegerValue) decode(manager.executeRespBytes(command("INCR", "count")))).value()).toBe(1L);
            expect(((RespValue.IntegerValue) decode(manager.executeRespBytes(command("INCR", "count")))).value()).toBe(2L);
            instanceOf(RespValue.SimpleString.class, decode(manager.executeRespBytes(command("SELECT", "1"))));
            instanceOf(RespValue.SimpleString.class, decode(manager.executeRespBytes(command("SET", "db1", "value"))));
            instanceOf(RespValue.SimpleString.class, decode(manager.executeRespBytes(command("SELECT", "0"))));
            instanceOf(RespValue.SimpleString.class, decode(manager.executeRespBytes(command("SET", "ttl", "value"))));
            expect(((RespValue.IntegerValue) decode(manager.executeRespBytes(command("EXPIRE", "ttl", "60")))).value()).toBe(1L);
        }

        byte[] rawAof = Files.readAllBytes(aofPath);
        ArrayList<List<String>> frames = new ArrayList<>();
        int offset = 0;
        while (offset < rawAof.length) {
            RespCodec.DecodeResult decoded = RespCodec.decode(rawAof, offset);
            expect(decoded).toBeNotNull();
            frames.add(arrayStrings((RespValue.ArrayValue) decoded.value()));
            offset = decoded.nextOffset();
        }
        expect(frames.get(0)).toBe(List.of("SET", "persistent", "yes"));
        expect(frames.contains(List.of("SELECT", "1"))).toBeTrue();
        expect(frames.contains(List.of("SET", "db1", "value"))).toBeTrue();
        expect(frames.stream().anyMatch(parts -> parts.size() == 3 && parts.get(0).equals("EXPIREAT") && parts.get(1).equals("ttl"))).toBeTrue();

        try (DataStoreManager manager = new DataStoreManager(aofPath)) {
            RespValue.BulkString persisted = (RespValue.BulkString) decode(manager.executeRespBytes(command("GET", "persistent")));
            expect(new String(persisted.value(), StandardCharsets.UTF_8)).toBe("yes");

            RespValue.BulkString count = (RespValue.BulkString) decode(manager.executeRespBytes(command("GET", "count")));
            expect(new String(count.value(), StandardCharsets.UTF_8)).toBe("2");

            instanceOf(RespValue.SimpleString.class, decode(manager.executeRespBytes(command("SELECT", "1"))));
            RespValue.BulkString db1 = (RespValue.BulkString) decode(manager.executeRespBytes(command("GET", "db1")));
            expect(new String(db1.value(), StandardCharsets.UTF_8)).toBe("value");

            instanceOf(RespValue.SimpleString.class, decode(manager.executeRespBytes(command("SELECT", "0"))));
            RespValue.IntegerValue ttl = (RespValue.IntegerValue) decode(manager.executeRespBytes(command("TTL", "ttl")));
            expect(ttl.value() >= 0 && ttl.value() <= 60).toBeTrue();
        }
    }

    private static byte[] command(String... parts) {
        ArrayList<RespValue> values = new ArrayList<>();
        for (String part : parts) {
            values.add(new RespValue.BulkString(part.getBytes(StandardCharsets.UTF_8)));
        }
        return RespCodec.encode(new RespValue.ArrayValue(values));
    }

    private static RespValue decode(byte[] bytes) {
        RespCodec.DecodeResult decoded = RespCodec.decode(bytes);
        expect(decoded).toBeNotNull();
        return decoded.value();
    }

    private static List<String> arrayStrings(RespValue.ArrayValue value) {
        ArrayList<String> parts = new ArrayList<>();
        for (RespValue item : value.value()) {
            parts.add(new String(((RespValue.BulkString) item).value(), StandardCharsets.UTF_8));
        }
        return parts;
    }
}
