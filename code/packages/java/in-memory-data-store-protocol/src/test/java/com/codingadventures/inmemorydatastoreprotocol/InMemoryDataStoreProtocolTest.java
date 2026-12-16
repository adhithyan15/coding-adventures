package com.codingadventures.inmemorydatastoreprotocol;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.respprotocol.RespValue;
import java.nio.charset.StandardCharsets;
import java.util.List;

public final class InMemoryDataStoreProtocolTest {

    private InMemoryDataStoreProtocolTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "buildsCommandFramesFromRespArrays", InMemoryDataStoreProtocolTest::buildsCommandFramesFromRespArrays);
        add(suite, "convertsResponsesBackToRespValues", InMemoryDataStoreProtocolTest::convertsResponsesBackToRespValues);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Body body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Exception e) {
                return Verdict.fail(FailureIds.PANIC, e.toString());
            }
        });
    }

    static void buildsCommandFramesFromRespArrays() throws Exception {
        CommandFrame frame = CommandFrame.fromRespValue(new RespValue.ArrayValue(List.of(
                new RespValue.BulkString("SET".getBytes(StandardCharsets.UTF_8)),
                new RespValue.BulkString("alpha".getBytes(StandardCharsets.UTF_8)),
                new RespValue.BulkString("1".getBytes(StandardCharsets.UTF_8))
        )));

        expect(frame).toBeNotNull();
        expect(frame.command()).toBe("SET");
        expect(frame.args().size()).toBe(2);
    }

    static void convertsResponsesBackToRespValues() throws Exception {
        RespValue value = EngineResponse.integer(42).toRespValue();
        expect(value).toBeInstanceOf(RespValue.IntegerValue.class);
        expect(((RespValue.IntegerValue) value).value()).toBe(42L);
    }
}
