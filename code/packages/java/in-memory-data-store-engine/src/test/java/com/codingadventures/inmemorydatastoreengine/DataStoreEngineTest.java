package com.codingadventures.inmemorydatastoreengine;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

import com.codingadventures.inmemorydatastoreprotocol.CommandFrame;
import com.codingadventures.inmemorydatastoreprotocol.EngineResponse;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/**
 * Cases run on test-bootstrap's L0 runner (no JUnit).
 */
public final class DataStoreEngineTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        add(suite, "handlesStringRoundTripsAndIntegers", DataStoreEngineTest::handlesStringRoundTripsAndIntegers);
        add(suite, "handlesHashListAndSetCommands", DataStoreEngineTest::handlesHashListAndSetCommands);
        add(suite, "handlesExpiryAndDatabaseSelection", DataStoreEngineTest::handlesExpiryAndDatabaseSelection);
        add(suite, "handlesIndexedKeysRenameAndTtl", DataStoreEngineTest::handlesIndexedKeysRenameAndTtl);
        add(suite, "handlesSetAlgebraCommands", DataStoreEngineTest::handlesSetAlgebraCommands);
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

    private static byte[] bytes(String value) {
        return value.getBytes(StandardCharsets.UTF_8);
    }

    private static List<String> arrayStrings(EngineResponse.ArrayValue value) {
        ArrayList<String> decoded = new ArrayList<>();
        expect(value.value()).toBeNotNull();
        for (EngineResponse item : value.value()) {
            EngineResponse.BulkString bulk = (EngineResponse.BulkString) item;
            decoded.add(new String(bulk.value(), StandardCharsets.UTF_8));
        }
        return decoded;
    }

    static void handlesStringRoundTripsAndIntegers() {
        DataStoreEngine engine = new DataStoreEngine();
        instanceOf(EngineResponse.SimpleString.class, engine.executeFrame(CommandFrame.fromParts(List.of(bytes("SET"), bytes("alpha"), bytes("1")))));
        EngineResponse.BulkString get = (EngineResponse.BulkString) engine.executeFrame(CommandFrame.fromParts(List.of(bytes("GET"), bytes("alpha"))));
        expect(new String(get.value(), StandardCharsets.UTF_8)).toBe("1");
        EngineResponse.IntegerValue incr = (EngineResponse.IntegerValue) engine.executeFrame(CommandFrame.fromParts(List.of(bytes("INCR"), bytes("alpha"))));
        expect(incr.value()).toBe(2L);
    }

    static void handlesHashListAndSetCommands() {
        DataStoreEngine engine = new DataStoreEngine();
        EngineResponse.IntegerValue hset = (EngineResponse.IntegerValue) engine.executeFrame(CommandFrame.fromParts(List.of(bytes("HSET"), bytes("user:1"), bytes("name"), bytes("Ada"))));
        expect(hset.value()).toBe(1L);
        EngineResponse.BulkString hget = (EngineResponse.BulkString) engine.executeFrame(CommandFrame.fromParts(List.of(bytes("HGET"), bytes("user:1"), bytes("name"))));
        expect(new String(hget.value(), StandardCharsets.UTF_8)).toBe("Ada");

        engine.executeFrame(CommandFrame.fromParts(List.of(bytes("LPUSH"), bytes("queue"), bytes("b"), bytes("a"))));
        EngineResponse.ArrayValue range = (EngineResponse.ArrayValue) engine.executeFrame(CommandFrame.fromParts(List.of(bytes("LRANGE"), bytes("queue"), bytes("0"), bytes("-1"))));
        expect(range.value().size()).toBe(2);

        engine.executeFrame(CommandFrame.fromParts(List.of(bytes("SADD"), bytes("tags"), bytes("red"), bytes("blue"))));
        EngineResponse.IntegerValue scard = (EngineResponse.IntegerValue) engine.executeFrame(CommandFrame.fromParts(List.of(bytes("SCARD"), bytes("tags"))));
        expect(scard.value()).toBe(2L);

        EngineResponse.IntegerValue zadd = (EngineResponse.IntegerValue) engine.executeFrame(CommandFrame.fromParts(List.of(
            bytes("ZADD"), bytes("scores"), bytes("1"), bytes("alice"), bytes("2"), bytes("bob"), bytes("1.5"), bytes("cara")
        )));
        expect(zadd.value()).toBe(3L);
        EngineResponse.ArrayValue zrange = (EngineResponse.ArrayValue) engine.executeFrame(CommandFrame.fromParts(List.of(
            bytes("ZRANGE"), bytes("scores"), bytes("0"), bytes("-1"), bytes("WITHSCORES")
        )));
        expect(zrange.value().size()).toBe(6);
        EngineResponse.IntegerValue zrank = (EngineResponse.IntegerValue) engine.executeFrame(CommandFrame.fromParts(List.of(
            bytes("ZRANK"), bytes("scores"), bytes("cara")
        )));
        expect(zrank.value()).toBe(1L);

        EngineResponse.IntegerValue pfadd = (EngineResponse.IntegerValue) engine.executeFrame(CommandFrame.fromParts(List.of(
            bytes("PFADD"), bytes("visitors"), bytes("alice"), bytes("bob")
        )));
        expect(pfadd.value()).toBe(1L);
        EngineResponse.IntegerValue pfcount = (EngineResponse.IntegerValue) engine.executeFrame(CommandFrame.fromParts(List.of(
            bytes("PFCOUNT"), bytes("visitors")
        )));
        expect(pfcount.value() >= 2).toBeTrue();
    }

    static void handlesExpiryAndDatabaseSelection() {
        DataStoreEngine engine = new DataStoreEngine();
        engine.executeFrame(CommandFrame.fromParts(List.of(bytes("SET"), bytes("ttl"), bytes("value"))));
        long expired = (DataStoreEngine.currentTimeMs() / 1000L) - 1L;
        engine.executeFrame(CommandFrame.fromParts(List.of(bytes("EXPIREAT"), bytes("ttl"), bytes(Long.toString(expired)))));
        EngineResponse.BulkString value = (EngineResponse.BulkString) engine.executeFrame(CommandFrame.fromParts(List.of(bytes("GET"), bytes("ttl"))));
        expect(value.value()).toBeNull();

        engine.executeFrame(CommandFrame.fromParts(List.of(bytes("SELECT"), bytes("1"))));
        engine.executeFrame(CommandFrame.fromParts(List.of(bytes("SET"), bytes("alpha"), bytes("db1"))));
        EngineResponse.IntegerValue dbsize = (EngineResponse.IntegerValue) engine.executeFrame(CommandFrame.fromParts(List.of(bytes("DBSIZE"))));
        expect(dbsize.value()).toBe(1L);
    }

    static void handlesIndexedKeysRenameAndTtl() {
        DataStoreEngine engine = new DataStoreEngine();
        engine.executeFrame(CommandFrame.fromParts(List.of(bytes("SET"), bytes("user:1"), bytes("Ada"))));
        engine.executeFrame(CommandFrame.fromParts(List.of(bytes("SET"), bytes("user:2"), bytes("Lin"))));
        engine.executeFrame(CommandFrame.fromParts(List.of(bytes("RENAME"), bytes("user:1"), bytes("user:one"))));

        EngineResponse.ArrayValue userKeys = (EngineResponse.ArrayValue) engine.executeFrame(
            CommandFrame.fromParts(List.of(bytes("KEYS"), bytes("user:*")))
        );
        expect(arrayStrings(userKeys)).toBe(List.of("user:2", "user:one"));

        engine.executeFrame(CommandFrame.fromParts(List.of(bytes("EXPIRE"), bytes("user:one"), bytes("10"))));
        EngineResponse.IntegerValue ttl = (EngineResponse.IntegerValue) engine.executeFrame(
            CommandFrame.fromParts(List.of(bytes("TTL"), bytes("user:one")))
        );
        expect(ttl.value() >= 0 && ttl.value() <= 10).toBeTrue();
    }

    static void handlesSetAlgebraCommands() {
        DataStoreEngine engine = new DataStoreEngine();
        engine.executeFrame(CommandFrame.fromParts(List.of(bytes("SADD"), bytes("left"), bytes("a"), bytes("b"), bytes("c"))));
        engine.executeFrame(CommandFrame.fromParts(List.of(bytes("SADD"), bytes("right"), bytes("b"), bytes("c"), bytes("d"))));

        EngineResponse.ArrayValue union = (EngineResponse.ArrayValue) engine.executeFrame(
            CommandFrame.fromParts(List.of(bytes("SUNION"), bytes("left"), bytes("right")))
        );
        expect(arrayStrings(union)).toBe(List.of("a", "b", "c", "d"));

        EngineResponse.ArrayValue intersection = (EngineResponse.ArrayValue) engine.executeFrame(
            CommandFrame.fromParts(List.of(bytes("SINTER"), bytes("left"), bytes("right")))
        );
        expect(arrayStrings(intersection)).toBe(List.of("b", "c"));

        EngineResponse.ArrayValue difference = (EngineResponse.ArrayValue) engine.executeFrame(
            CommandFrame.fromParts(List.of(bytes("SDIFF"), bytes("left"), bytes("right")))
        );
        expect(arrayStrings(difference)).toBe(List.of("a"));
    }
}
