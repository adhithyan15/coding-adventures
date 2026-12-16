package com.codingadventures.testbootstrap.tfv;

import com.codingadventures.testbootstrap.support.Cases;
import static com.codingadventures.testbootstrap.support.Assertions.assertArrayEquals;
import static com.codingadventures.testbootstrap.support.Assertions.assertEquals;
import static com.codingadventures.testbootstrap.support.Assertions.assertFalse;
import static com.codingadventures.testbootstrap.support.Assertions.assertThrows;
import static com.codingadventures.testbootstrap.support.Assertions.assertTrue;

import java.math.BigInteger;
import java.util.List;
import java.util.Map;
import java.util.Optional;

public class TfvTest {
  private static String doc(String record) {
    return "tfv 1\n" + record + "\n";
  }

  void acceptsWellFormedDocuments() {
    String[] good = {
      "tfv 1\n",
      "tfv 1",
      "tfv 1\n# a comment\n\n",
      doc("a.b/c-d_e R0"),
      doc("r R1 Kop S706274"),
      doc("r R2 Kn N Kt T"),
      doc("r R1 Kf F"),
      doc("r R1 Ki I0"),
      doc("r R1 Ki I-7"),
      doc("r R1 Ki I" + "9".repeat(1000)),
      doc("r R1 Kd D3ff0000000000000"),
      doc("r R1 Kd D7ff8000000000000"),
      doc("r R1 Kd D7ff0000000000000"),
      doc("r R1 Kx X"),
      doc("r R1 Kx X00ff"),
      doc("r R1 Ks S68c3a9"),
      doc("r R1 Kl L0"),
      doc("r R1 Kl L2 I1 L1 N"),
      doc("r R1 Km M0"),
      doc("r R1 Km M2 I1 I2 I2 I3"),
      "tfv 1\nr R0\ns R0\n",
    };
    for (String g : good) {
      Tfv.validate(g);
      assertTrue(Tfv.isValid(g));
    }
  }

  void rejectsMalformedDocuments() {
    String d200 = "L1 ".repeat(100);
    String deepOk = "r R1 Kx " + "L1 ".repeat(63) + "N";
    String deepBad = "r R1 Kx " + "L1 ".repeat(65) + "N";
    String[] bad = {
      "", "\n", "bad header\n", "tfv 2\n", "tfv  1\n", "TFV 1\n", " tfv 1\n",
      doc("r R1 Kop S706274 Kdata XFF"), // the corpus case: uppercase / odd hex
      doc("r"), doc(" r R0"), doc("r R0 "), doc("r  R0"), doc("r R1"), doc("r R2 Ka N"), doc("r R0 N"),
      doc("r R01"), doc("r RX"), doc("r R"), doc("r R9999999999"), doc("r S1"), doc("bad!id R0"), doc("R0"),
      doc("r R2 Ka N Ka N"), doc("r R1 Ba N"), doc("r R1 K N"), doc("r R1 KA N"), doc("r R1 K1a N"),
      doc("r R1 Ki I"), doc("r R1 Ki I-"), doc("r R1 Ki I-0"), doc("r R1 Ki I007"), doc("r R1 Ki I1a"), doc("r R1 Ki I+1"),
      doc("r R1 Ki I" + "9".repeat(1001)),
      doc("r R1 Kd D3ff000000000000"), doc("r R1 Kd D3FF0000000000000"), doc("r R1 Kd Dzz"),
      doc("r R1 Kn Nx"), doc("r R1 Kn Tx"), doc("r R1 Kn Fx"),
      doc("r R1 Kx Xf"), doc("r R1 Kx XFF"), doc("r R1 Kx Xgg"),
      doc("r R1 Ks Sf"), doc("r R1 Ks Sff"), doc("r R1 Ks Sc3"), doc("r R1 Ks SZZ"),
      doc("r R1 Kl L"), doc("r R1 Kl L01"), doc("r R1 Kl L2 N"), doc("r R1 Kl Lx"),
      doc("r R1 Km M1 N"), doc("r R1 Km M2 I1 I2 I1 I3"), doc("r R1 Km M1 I1"),
      doc("r R1 Kz Q"),
      doc("r R1 Ka N extra"),
      doc("r R0\r"),
      doc("r R1 Ka N\r"),
      "tfv 1\nr R0\nr R0\n",
      doc("r R1 Kx " + d200 + "N"),
      doc(deepBad),
      doc("r R1 Km M1 L1 N N") , // a (list) key is fine, but this one is incomplete? covered below
      "tfv 1\n\uD800\n",
      "x".repeat(Tfv.MAX_INPUT + 1),
    };
    int rejected = 0;
    for (String b : bad) {
      if (b.equals(doc("r R1 Km M1 L1 N N"))) {
        continue; // well-formed: map with list key [N] -> N
      }
      assertFalse(Tfv.isValid(b), "accepted: " + b.substring(0, Math.min(60, b.length())));
      assertThrows(Tfv.InvalidTfvException.class, () -> Tfv.validate(b));
      rejected++;
    }
    assertTrue(rejected > 60);
    assertTrue(Tfv.isValid(doc(deepOk)));
    assertTrue(Tfv.isValid(doc("r R1 Km M1 L1 N N")));
  }

  void errorsNameTheLineAndClipTokens() {
    String huge = "I" + "9".repeat(5000);
    Tfv.InvalidTfvException e = assertThrows(Tfv.InvalidTfvException.class, () -> Tfv.validate("tfv 1\nr R1 Ki " + huge + "\n"));
    assertTrue(e.getMessage().contains("line 2"));
    assertTrue(e.getMessage().length() < 300);
    Tfv.InvalidTfvException tok = assertThrows(Tfv.InvalidTfvException.class, () -> Tfv.validate("tfv 1\nr R1 Kx X" + "G".repeat(5000) + "\n"));
    assertTrue(tok.getMessage().length() < 300);
    Tfv.InvalidTfvException dup = assertThrows(Tfv.InvalidTfvException.class, () -> Tfv.validate("tfv 1\nr R0\nr R0\n"));
    assertTrue(dup.getMessage().contains("duplicate record id"));
    assertTrue(assertThrows(Tfv.InvalidTfvException.class, () -> Tfv.validate("bad header\n")).getMessage().contains("first line"));
  }

  void countsDoNotReserveMemory() {
    // A count of 999,999,999 with no tokens present fails fast ("ends early").
    assertFalse(Tfv.isValid(doc("r R1 Kl L999999999")));
    assertFalse(Tfv.isValid(doc("r R1 Km M999999999")));
  }

  void parseEncodeAndEqualityRoundTripEveryKind() {
    String[] tokens = {
      "N",
      "T",
      "F",
      "I0",
      "I-12",
      "I" + "9".repeat(Tfv.MAX_INT_DIGITS),
      "D8000000000000000",
      "D0000000000000000",
      "D7ff8000000000000",
      "D7ff0000000000001",
      "X",
      "X00ff",
      "S",
      "S68c3a9",
      "L0",
      "L2 I1 L1 N",
      "M2 S61 T I1 X00",
    };
    for (String tok : tokens) {
      String file = "tfv 1\nr R1 Kv " + tok + "\n";
      List<TfvRecord> records = Tfv.parseFile(file);
      assertEquals(1, records.size());
      TfvValue parsed = records.get(0).field("v").orElseThrow();
      assertEquals(tok, Tfv.encode(parsed));
      assertEquals(file, Tfv.encodeFile(records));
    }
    assertEquals(Optional.empty(), Tfv.parseFile("tfv 1\nr R0\n").get(0).field("missing"));
  }

  void ieee754BitEqualityAndNanCanonicalisation() {
    TfvValue negZero = TfvValue.f64(-0.0d);
    TfvValue posZero = TfvValue.f64(0.0d);
    TfvValue qNan = TfvValue.f64Bits(0x7ff8_0000_0000_0000L);
    TfvValue sNan = TfvValue.f64Bits(0x7ff0_0000_0000_0001L);
    TfvValue posInf = TfvValue.f64(Double.POSITIVE_INFINITY);

    assertFalse(Tfv.valuesEqual(negZero, posZero));
    assertFalse(Tfv.f64Equals(-0.0d, 0.0d));
    assertTrue(Tfv.valuesEqual(qNan, sNan));
    assertTrue(Tfv.f64Equals(Double.NaN, Double.longBitsToDouble(0x7ff0_0000_0000_0001L)));
    assertFalse(Tfv.valuesEqual(posInf, qNan));
    assertFalse(Tfv.valuesEqual(TfvValue.of(1), TfvValue.f64(1.0)));
    assertFalse(Tfv.valuesEqual(TfvValue.bytes(new byte[] {'a'}), TfvValue.text("a")));

    // Map with two distinct NaN payloads must be rejected as duplicate keys.
    assertFalse(Tfv.isValid("tfv 1\nr R1 Km M2 D7ff8000000000000 I1 D7ff0000000000001 I2\n"));
    assertThrows(
        IllegalArgumentException.class,
        () ->
            TfvValue.map(
                List.of(
                    new TfvValue.MapVal.Entry(qNan, TfvValue.of(1)),
                    new TfvValue.MapVal.Entry(sNan, TfvValue.of(2)))));
  }

  void valueAstAccessorsAndValidation() {
    assertTrue(TfvValue.ofNull().isNull());
    assertEquals(Optional.of(true), TfvValue.of(true).asBool());
    assertEquals(Optional.empty(), TfvValue.NULL.asBool());
    assertEquals(Optional.of(BigInteger.TEN), TfvValue.of(10).asBigInteger());
    assertEquals(Optional.of(-1L), TfvValue.of(new BigInteger("18446744073709551615")).asU64());
    assertEquals(Optional.empty(), TfvValue.of(-1).asU64());
    assertEquals(Optional.empty(), TfvValue.of(BigInteger.ONE.shiftLeft(64)).asU64());
    assertEquals(Optional.of(0x8000_0000_0000_0000L), TfvValue.f64(-0.0).asF64Bits());
    assertArrayEquals(new byte[] {1, 2}, TfvValue.bytes(new byte[] {1, 2}).asBytes().orElseThrow());
    assertEquals(Optional.of("hi"), TfvValue.text("hi").asText());
    assertEquals(Optional.of(List.of(TfvValue.NULL)), TfvValue.list(TfvValue.NULL).asList());
    TfvValue.MapVal map = TfvValue.map(List.of(new TfvValue.MapVal.Entry(TfvValue.text("k"), TfvValue.of(1))));
    assertTrue(map.asMap().isPresent());

    assertThrows(
        IllegalArgumentException.class,
        () -> TfvValue.of(BigInteger.TEN.pow(Tfv.MAX_INT_DIGITS)));

    // Line numbers and null checks
    Tfv.InvalidTfvException err = assertThrows(Tfv.InvalidTfvException.class, () -> Tfv.parseFile(null));
    assertEquals(0, err.line());
    assertFalse(Tfv.isValid(null));
    Tfv.InvalidTfvException lineErr =
        assertThrows(Tfv.InvalidTfvException.class, () -> Tfv.parseFile("tfv 1\na R0\nb R0 extra\n"));
    assertEquals(3, lineErr.line());

    // fromJava conversions
    TfvValue converted =
        Tfv.fromJava(
            Map.of(
                "a",
                List.of(1, 2L, (byte) 3, (short) 4, BigInteger.TEN, true, 1.5f, 2.5d, new byte[] {9})));
    assertTrue(converted instanceof TfvValue.MapVal);
    assertTrue(Tfv.fromJava(null).isNull());
    assertThrows(IllegalArgumentException.class, () -> Tfv.fromJava(new Object()));

    // encodeRecord / encodeFile validation
    assertThrows(Tfv.InvalidTfvException.class, () -> Tfv.encodeRecord(new TfvRecord("bad!", List.of())));
    assertThrows(
        Tfv.InvalidTfvException.class,
        () -> Tfv.encodeRecord(new TfvRecord("ok", List.of(new TfvRecord.Field("Bad", TfvValue.NULL)))));
    assertThrows(
        Tfv.InvalidTfvException.class,
        () ->
            Tfv.encodeRecord(
                new TfvRecord(
                    "ok",
                    List.of(
                        new TfvRecord.Field("x", TfvValue.NULL),
                        new TfvRecord.Field("x", TfvValue.TRUE)))));
    assertThrows(
        Tfv.InvalidTfvException.class,
        () ->
            Tfv.encodeFile(
                List.of(new TfvRecord("dup", List.of()), new TfvRecord("dup", List.of()))));
  }

  /**
   * Registers every case of this class on the L0 suite, one per former JUnit
   * {@code @Test}; the id is {@code TfvTest.<method>}. Each case gets a fresh
   * instance, matching JUnit's per-method lifecycle.
   */
  public static void register(Cases cases) {
    cases.add("TfvTest.acceptsWellFormedDocuments", () -> new TfvTest().acceptsWellFormedDocuments());
    cases.add("TfvTest.rejectsMalformedDocuments", () -> new TfvTest().rejectsMalformedDocuments());
    cases.add("TfvTest.errorsNameTheLineAndClipTokens", () -> new TfvTest().errorsNameTheLineAndClipTokens());
    cases.add("TfvTest.countsDoNotReserveMemory", () -> new TfvTest().countsDoNotReserveMemory());
    cases.add("TfvTest.parseEncodeAndEqualityRoundTripEveryKind", () -> new TfvTest().parseEncodeAndEqualityRoundTripEveryKind());
    cases.add("TfvTest.ieee754BitEqualityAndNanCanonicalisation", () -> new TfvTest().ieee754BitEqualityAndNanCanonicalisation());
    cases.add("TfvTest.valueAstAccessorsAndValidation", () -> new TfvTest().valueAstAccessorsAndValidation());
  }
}
