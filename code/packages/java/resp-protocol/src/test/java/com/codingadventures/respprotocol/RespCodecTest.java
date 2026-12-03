package com.codingadventures.respprotocol;

import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.nio.charset.StandardCharsets;
import java.util.List;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

public final class RespCodecTest {

    private RespCodecTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        suite.add("resp_codec/encodes_and_decodes_command_arrays", ctx -> {
            RespValue.ArrayValue command = new RespValue.ArrayValue(List.of(
                    new RespValue.BulkString("PING".getBytes(StandardCharsets.UTF_8)),
                    new RespValue.BulkString("hello".getBytes(StandardCharsets.UTF_8))
            ));

            byte[] encoded = RespCodec.encode(command);
            RespCodec.DecodeResult decoded = RespCodec.decode(encoded);

            expect(decoded).toBeNotNull();
            expect(decoded.nextOffset()).toBe(encoded.length);
            RespValue.ArrayValue array = (RespValue.ArrayValue) decoded.value();
            expect(array.value().size()).toBe(2);
            return Verdict.PASS;
        });

        suite.add("resp_codec/returns_null_for_incomplete_frames", ctx -> {
            expect(RespCodec.decode("$5\r\nhel".getBytes(StandardCharsets.UTF_8))).toBeNull();
            return Verdict.PASS;
        });
    }
}
