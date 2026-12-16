package com.codingadventures.historicalweb;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;

import com.codingadventures.testbootstrap.fuzz.Fuzz;
import com.codingadventures.testbootstrap.fuzz.Handle;
import com.codingadventures.testbootstrap.fuzz.Options;
import com.codingadventures.testbootstrap.fuzz.Report;
import com.codingadventures.testbootstrap.pbt.Gen;
import com.codingadventures.testbootstrap.pbt.Gens;
import com.codingadventures.testbootstrap.pbt.Runner;
import com.codingadventures.testbootstrap.pbt.Verdict;
import com.codingadventures.testbootstrap.corpusjson.StrictJson;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.OptionalInt;

/** Public-API assurance against HWEB00, with independent byte and arena invariants. */
/**
 * Cases run on test-bootstrap's L0 runner (no JUnit).
 */
public final class HistoricalWebAssuranceTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        add(suite, "sharedHttpAndExchangeFixturesReplayExactly", HistoricalWebAssuranceTest::sharedHttpAndExchangeFixturesReplayExactly);
        add(suite, "allUtf16CodeUnitsAndTwoUnitScalarsHaveExactAdmission", HistoricalWebAssuranceTest::allUtf16CodeUnitsAndTwoUnitScalarsHaveExactAdmission);
        add(suite, "allIsolatedResponseOctetsUseUnsignedAsciiAdmission", HistoricalWebAssuranceTest::allIsolatedResponseOctetsUseUnsignedAsciiAdmission);
        add(suite, "exhaustiveShortRequestPayloadsMatchIndependentFullWireOracle", HistoricalWebAssuranceTest::exhaustiveShortRequestPayloadsMatchIndependentFullWireOracle);
        add(suite, "seededPbtChecksArbitraryAndGuaranteedValidAddresses", HistoricalWebAssuranceTest::seededPbtChecksArbitraryAndGuaranteedValidAddresses);
        add(suite, "deterministicFuzzUsesSemanticEdgesOracleAndArenaChecks", HistoricalWebAssuranceTest::deterministicFuzzUsesSemanticEdgesOracleAndArenaChecks);
        add(suite, "arenaOwnershipAnchorAttributesRawTextAndDeepMalformedEnds", HistoricalWebAssuranceTest::arenaOwnershipAnchorAttributesRawTextAndDeepMalformedEnds);
        add(suite, "rawModesUseAbsoluteSourceOffsetsAndPreserveSupplementaryText", HistoricalWebAssuranceTest::rawModesUseAbsoluteSourceOffsetsAndPreserveSupplementaryText);
        add(suite, "exactErrorOffsetsAndInputOutputSnapshots", HistoricalWebAssuranceTest::exactErrorOffsetsAndInputOutputSnapshots);
    }

    private static void add(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return com.codingadventures.testbootstrap.l0.Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return com.codingadventures.testbootstrap.l0.Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Throwable t) {
                return com.codingadventures.testbootstrap.l0.Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "unexpected " + t);
            }
        });
    }

    /** Asserts the runtime type and returns the value narrowed to it. */
    private static <T> T instanceOf(Class<T> type, Object value) {
        expect(value).toBeInstanceOf(type);
        return type.cast(value);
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

  private static final int HTTP_CASES = (1 + 256 + 256 * 256) * 2;

  private static byte[] ascii(String text) {
    return text.getBytes(StandardCharsets.US_ASCII);
  }

  private static byte[] bytes(String hex) {
    if ((hex.length() & 1) != 0) {
      throw new AssertionError("odd-length fixture hex: " + hex);
    }
    byte[] out = new byte[hex.length() / 2];
    for (int i = 0; i < out.length; i++) {
      int high = Character.digit(hex.charAt(2 * i), 16);
      int low = Character.digit(hex.charAt(2 * i + 1), 16);
      if (high < 0 || low < 0) {
        throw new AssertionError("invalid fixture hex: " + hex);
      }
      out[i] = (byte) ((high << 4) | low);
    }
    return out;
  }

  private static Map<?, ?> object(Object value, String where) {
    instanceOf(Map.class, value);
    return (Map<?, ?>) value;
  }

  private static List<?> array(Object value, String where) {
    instanceOf(List.class, value);
    return (List<?>) value;
  }

  private static Object required(Map<?, ?> object, String key) {
    expect(object.containsKey(key)).toBeTrue();
    return object.get(key);
  }

  private static String string(Object value, String where) {
    instanceOf(String.class, value);
    return (String) value;
  }

  private static Map<?, ?> fixture() throws IOException {
    Path current = Path.of(System.getProperty("user.dir")).toAbsolutePath();
    while (current != null) {
      Path candidate = current.resolve("code/specs/fixtures/historical-web-v1/vectors.json");
      if (Files.isRegularFile(candidate)) {
        Object parsed = StrictJson.parse(Files.readAllBytes(candidate));
        return object(parsed, "root");
      }
      current = current.getParent();
    }
    throw new AssertionError("cannot locate canonical historical-web-v1 fixture");
  }

  private static void assertTree(HtmlDocument document, List<?> expectedRoots) {
    expect(document.rootCount()).toBe(expectedRoots.size());
    expect(document.firstRoot()).toBe(expectedRoots.isEmpty() ? -1 : 0);
    int root = document.rootCount() == 0 ? -1 : document.firstRoot();
    for (Object expected : expectedRoots) {
      expect(root >= 0).toBeTrue();
      assertNode(document, expected, root);
      root = document.nodeAt(root).nextSiblingIndex();
    }
    expect(root).toBe(-1);
  }

  private static void assertNode(HtmlDocument document, Object expected, int index) {
    HtmlNode actual = document.nodeAt(index);
    if (expected instanceof String text) {
      expect(actual.kind()).toBe(HtmlNodeKind.TEXT);
      expect(actual.text()).toBe(text);
      expect(actual.firstChildIndex()).toBe(-1);
      expect(actual.attributeCount()).toBe(0);
      return;
    }
    Map<?, ?> element = object(expected, "tree element");
    expect(actual.kind()).toBe(HtmlNodeKind.ELEMENT);
    expect(actual.tag()).toBe(string(required(element, "tag"), "tag"));
    Map<?, ?> expectedAttributes = object(required(element, "attributes"), "attributes");
    expect(actual.attributeCount()).toBe(expectedAttributes.size());
    int attrIndex = actual.firstAttributeIndex();
    for (Map.Entry<?, ?> entry : expectedAttributes.entrySet()) {
      HtmlAttribute attr = document.attributeAt(attrIndex++);
      expect(attr.name()).toBe(entry.getKey());
      expect(attr.value()).toBe(entry.getValue());
    }
    List<?> children = array(required(element, "children"), "children");
    int child = actual.firstChildIndex();
    for (Object expectedChild : children) {
      expect(child >= 0).toBeTrue();
      assertNode(document, expectedChild, child);
      child = document.nodeAt(child).nextSiblingIndex();
    }
    expect(child).toBe(-1);
  }

  private static boolean validArena(HtmlDocument document) {
    int count = document.nodeCount();
    if (document.nodes().size() != count || document.attributes().size() != document.attributeCount()) return false;
    if (count == 0 ? document.rootCount() != 0 || document.firstRoot() != -1 : document.firstRoot() != 0) return false;
    for (int i = 0; i < count; i++) {
      HtmlNode node = document.nodeAt(i);
      if (node.parentIndex() != -1 && (node.parentIndex() < 0 || node.parentIndex() >= i)) return false;
      if (node.firstChildIndex() != -1 && (node.firstChildIndex() <= i || node.firstChildIndex() >= count)) return false;
      if (node.nextSiblingIndex() != -1 && (node.nextSiblingIndex() <= i || node.nextSiblingIndex() >= count)) return false;
      if (node.attributeCount() == 0 ? node.firstAttributeIndex() != -1 : node.firstAttributeIndex() < 0) return false;
      if (node.firstAttributeIndex() >= 0 && node.firstAttributeIndex() + node.attributeCount() > document.attributeCount()) return false;
      int child = node.firstChildIndex();
      while (child >= 0) {
        if (child >= count || document.nodeAt(child).parentIndex() != i) return false;
        child = document.nodeAt(child).nextSiblingIndex();
      }
    }
    return true;
  }

  /** Oracle takes the complete wire so CR consumption depends on its actual terminator. */
  private static byte[] httpOracle(byte[] wire) {
    if (wire.length < 4 || wire[0] != 'G' || wire[1] != 'E' || wire[2] != 'T' || wire[3] != ' ') return null;
    int end;
    if (wire.length >= 6 && wire[wire.length - 2] == '\r' && wire[wire.length - 1] == '\n') {
      end = wire.length - 2;
    } else if (wire.length >= 5 && wire[wire.length - 1] == '\n') {
      end = wire.length - 1;
      if (end > 4 && wire[end - 1] == '\r') end--;
    } else {
      return null;
    }
    if (end <= 4) return null;
    byte[] address = Arrays.copyOfRange(wire, 4, end);
    for (byte raw : address) {
      int value = raw & 0xff;
      if (value < 0x21 || value > 0x7e) return null;
    }
    return address;
  }

  static void sharedHttpAndExchangeFixturesReplayExactly() throws IOException {
    Map<?, ?> root = fixture();
    Map<?, ?> http = object(required(root, "http-0.9"), "http-0.9");
    List<?> requests = array(required(http, "requests"), "requests");
    expect(requests.isEmpty()).toBeFalse();
    for (Object raw : requests) {
      Map<?, ?> request = object(raw, "request");
      byte[] address = string(required(request, "address"), "address").getBytes(StandardCharsets.US_ASCII);
      byte[] fixtureWire = bytes(string(required(request, "wire_hex"), "wire_hex"));
      byte[] canonical = new byte[address.length + 6];
      System.arraycopy(ascii("GET "), 0, canonical, 0, 4);
      System.arraycopy(address, 0, canonical, 4, address.length);
      canonical[canonical.length - 2] = '\r';
      canonical[canonical.length - 1] = '\n';
      expect(Http09.encodeRequest(address)).toEqual(canonical);
      expect(Http09.parseRequest(fixtureWire)).toEqual(address);
    }
    List<?> invalidAddresses = array(required(http, "invalid_addresses"), "invalid_addresses");
    List<?> invalidRequests = array(required(http, "invalid_request_hex"), "invalid_request_hex");
    List<?> responses = array(required(http, "responses"), "responses");
    List<?> invalidResponses = array(required(http, "invalid_response_hex"), "invalid_response_hex");
    expect(invalidAddresses.isEmpty()).toBeFalse();
    expect(invalidRequests.isEmpty()).toBeFalse();
    expect(responses.isEmpty()).toBeFalse();
    expect(invalidResponses.isEmpty()).toBeFalse();
    for (Object value : invalidAddresses) {
      HistoricalWebException error = thrown(HistoricalWebException.class, () -> Http09.encodeRequest(string(value, "invalid address").getBytes(StandardCharsets.UTF_8)));
      expect(error.kind()).toBe(HistoricalWebErrorKind.INVALID_ADDRESS);
    }
    for (Object value : invalidRequests) {
      HistoricalWebException error = thrown(HistoricalWebException.class, () -> Http09.parseRequest(bytes(string(value, "invalid request"))));
      expect(error.kind()).toBe(HistoricalWebErrorKind.INVALID_REQUEST);
    }
    for (Object value : responses) {
      Map<?, ?> response = object(value, "response");
      expect(Http09.decodeResponse(bytes(string(required(response, "wire_hex"), "wire_hex")))).toBe(string(required(response, "body"), "body"));
    }
    for (Object value : invalidResponses) {
      HistoricalWebException error = thrown(HistoricalWebException.class, () -> Http09.decodeResponse(bytes(string(value, "invalid response"))));
      expect(error.kind()).toBe(HistoricalWebErrorKind.INVALID_RESPONSE);
    }

    List<?> htmlCases = array(required(root, "html-tags-1992"), "html-tags-1992");
    expect(htmlCases.isEmpty()).toBeFalse();
    for (Object value : htmlCases) {
      Map<?, ?> html = object(value, "html case");
      HtmlDocument document = HtmlTags1992.parse(string(required(html, "source"), "source"));
      expect(validArena(document)).toBeTrue();
      assertTree(document, array(required(html, "tree"), "tree"));
    }
    List<?> exchanges = array(required(root, "exchanges"), "exchanges");
    expect(exchanges.isEmpty()).toBeFalse();
    for (Object value : exchanges) {
      Map<?, ?> exchange = object(value, "exchange");
      byte[] address = string(required(exchange, "address"), "address").getBytes(StandardCharsets.US_ASCII);
      expect(Http09.parseRequest(bytes(string(required(exchange, "request_hex"), "request_hex")))).toEqual(address);
      String body = Http09.decodeResponse(bytes(string(required(exchange, "response_hex"), "response_hex")));
      assertTree(HtmlTags1992.parse(body), array(required(exchange, "tree"), "tree"));
    }
  }

  static void allUtf16CodeUnitsAndTwoUnitScalarsHaveExactAdmission() {
    for (int value = 0; value <= 0xffff; value++) {
      char codeUnit = (char) value;
      String input = String.valueOf(codeUnit);
      if (Character.isSurrogate(codeUnit)) {
        HistoricalWebException error = thrown(HistoricalWebException.class, () -> HtmlTags1992.parse(input));
        expect(error.kind()).toBe(HistoricalWebErrorKind.INVALID_UNICODE);
        expect(error.offset()).toBe(OptionalInt.of(0));
      } else {
        HtmlDocument parsed = HtmlTags1992.parse(input);
        expect(parsed.rootCount()).toBe(1);
        expect(parsed.nodeAt(parsed.firstRoot()).text()).toBe(input);
      }
    }
    expect(HtmlTags1992.parse("\u0000😀").nodeAt(0).text()).toBe("\u0000😀");
    thrown(NullPointerException.class, () -> HtmlTags1992.parse(null));
  }

  static void allIsolatedResponseOctetsUseUnsignedAsciiAdmission() {
    for (int value = 0; value < 256; value++) {
      byte[] octet = { (byte) value };
      if (value <= 0x7f) {
        expect(Http09.decodeResponse(octet)).toBe(String.valueOf((char) value));
      } else {
        HistoricalWebException error = thrown(HistoricalWebException.class, () -> Http09.decodeResponse(octet));
        expect(error.kind()).toBe(HistoricalWebErrorKind.INVALID_RESPONSE);
        expect(error.offset()).toBe(OptionalInt.of(0));
      }
    }
  }

  static void exhaustiveShortRequestPayloadsMatchIndependentFullWireOracle() {
    int checked = 0;
    for (int length = 0; length <= 2; length++) {
      int words = 1 << (8 * length);
      for (int word = 0; word < words; word++) {
        byte[] payload = new byte[length];
        for (int i = 0; i < length; i++) payload[i] = (byte) (word >>> (8 * i));
        for (byte[] ending : List.of(new byte[] { '\n' }, new byte[] { '\r', '\n' })) {
          byte[] wire = new byte[4 + payload.length + ending.length];
          System.arraycopy(ascii("GET "), 0, wire, 0, 4);
          System.arraycopy(payload, 0, wire, 4, payload.length);
          System.arraycopy(ending, 0, wire, wire.length - ending.length, ending.length);
          byte[] expected = httpOracle(wire);
          try {
            byte[] actual = Http09.parseRequest(wire);
            expect(expected).toBeNotNull();
            expect(actual).toEqual(expected);
          } catch (HistoricalWebException error) {
            expect(expected).toBeNull();
            expect(error.kind()).toBe(HistoricalWebErrorKind.INVALID_REQUEST);
          }
          checked++;
        }
      }
    }
    expect(checked).toBe(HTTP_CASES);
  }

  private static String hex(byte[] bytes) {
    return java.util.HexFormat.of().formatHex(bytes);
  }

  private static void edge(Handle handle, String label) {
    handle.edge(Handle.edgeId(label));
  }

  static void seededPbtChecksArbitraryAndGuaranteedValidAddresses() {
    Verdict arbitrary = Runner.check(0x48454211L, Gens.bytes(0, 48), bytes -> {
      byte[] expected = httpOracle(bytes);
      try {
        byte[] parsed = Http09.parseRequest(bytes);
        return expected != null && Arrays.equals(expected, parsed)
            && Arrays.equals(parsed, Http09.parseRequest(Http09.encodeRequest(parsed)));
      } catch (HistoricalWebException error) {
        return expected == null && error.kind() == HistoricalWebErrorKind.INVALID_REQUEST;
      }
    }, new com.codingadventures.testbootstrap.pbt.Options(500, 1000,
        com.codingadventures.testbootstrap.pbt.CiMode.UNSET));
    arbitrary.assertPassed();

    Gen<byte[]> addresses = Gens.map(Gens.bytes(1, 64), source -> {
      byte[] address = source.clone();
      for (int i = 0; i < address.length; i++) address[i] = (byte) (0x21 + Byte.toUnsignedInt(address[i]) % 94);
      return address;
    });
    Runner.check(0x48454213L, addresses, address ->
        Arrays.equals(address, Http09.parseRequest(Http09.encodeRequest(address))),
        new com.codingadventures.testbootstrap.pbt.Options(400, 1000,
            com.codingadventures.testbootstrap.pbt.CiMode.UNSET)).assertPassed();
  }

  static void deterministicFuzzUsesSemanticEdgesOracleAndArenaChecks() {
    List<byte[]> seeds = List.of(
        ascii("GET /x\r\n"),
        ascii("<UL><LI>a<LI>b</UL>"),
        ascii("<A HREF=x>t</A>"),
        "<XMP>é</XMP>".getBytes(StandardCharsets.UTF_8),
        ascii("<"));
    Report report = Fuzz.run(seeds, new Options(2500, 0x48454212L, 512, 10, 500, 100_000, 1 << 20), (data, handle) -> {
      byte[] expected = httpOracle(data);
      try {
        byte[] actual = Http09.parseRequest(data);
        edge(handle, "http:accepted");
        if (!Arrays.equals(expected, actual)) throw new AssertionError("HTTP oracle mismatch");
      } catch (HistoricalWebException error) {
        edge(handle, "http:rejected");
        if (expected != null || error.kind() != HistoricalWebErrorKind.INVALID_REQUEST) throw error;
      }
      HtmlDocument document = HtmlTags1992.parse(new String(data, StandardCharsets.ISO_8859_1));
      edge(handle, document.rootCount() == 0 ? "html:empty" : "html:root");
      if (document.attributeCount() > 0) edge(handle, "html:attributes");
      if (document.nodeCount() > document.rootCount()) edge(handle, "html:children");
      if (!validArena(document)) throw new AssertionError("invalid arena");
    });
    expect(report.isClean()).toBeTrue();
    expect(report.iterations()).toBe(2500);
    expect(report.coverageTier()).toBe(Report.TIER_REPORTED);
  }

  static void arenaOwnershipAnchorAttributesRawTextAndDeepMalformedEnds() {
    String source = "\u0000😀prefix<TITLE>head</TITLE>suffix<A NAME HREF=/index NAME='' TYPE=x HREF=/ignored>left<!-- c --><unknown>right</A>";
    HtmlDocument document = HtmlTags1992.parse(source);
    expect(validArena(document)).toBeTrue();
    expect(document.nodeAt(document.firstRoot()).text()).toBe("\u0000😀prefix");
    HtmlNode anchor = document.nodes().stream().filter(n -> n.kind() == HtmlNodeKind.ELEMENT && n.tag().equals("a")).findFirst().orElseThrow();
    expect(anchor.attributeCount()).toBe(3);
    expect(document.attributeAt(anchor.firstAttributeIndex()).value()).toBeNull();
    expect(document.attributeAt(anchor.firstAttributeIndex() + 1).value()).toBe("/index");
    expect(document.attributeAt(anchor.firstAttributeIndex() + 2).value()).toBe("x");
    expect(document.nodeAt(anchor.firstChildIndex()).text()).toBe("leftright");

    thrown(UnsupportedOperationException.class, () -> document.nodes().add(anchor));
    thrown(UnsupportedOperationException.class, () -> document.attributes().clear());
    thrown(IndexOutOfBoundsException.class, () -> document.nodeAt(-1));
    thrown(IndexOutOfBoundsException.class, () -> document.attributeAt(document.attributeCount()));

    HtmlDocument raw = HtmlTags1992.parse("<XMP><A>&amp;</xMp><LISTING>a\r\nb</LISTING><PLAINTEXT><P>&lt;");
    expect(validArena(raw)).toBeTrue();
    List<String> literals = raw.nodes().stream().filter(n -> n.kind() == HtmlNodeKind.TEXT).map(HtmlNode::text).toList();
    expect(literals.contains("<A>&amp;")).toBeTrue();
    expect(literals.contains("a\nb")).toBeTrue();
    expect(literals.contains("<P>&lt;")).toBeTrue();

    int depth = 12000;
    String deep = "<ADDRESS>".repeat(depth) + "x</A></A>" + "</ADDRESS>".repeat(depth);
    HtmlDocument nested = HtmlTags1992.parse(deep);
    expect(nested.nodeCount()).toBe(depth + 1);
    expect(validArena(nested)).toBeTrue();
    expect(nested.nodeAt(nested.nodeCount() - 1).text()).toBe("x");

    HtmlDocument scopes = HtmlTags1992.parse("<UL><LI>outer<MENU><LI>inner</MENU><LI>next</UL><DL><DT>a<DL><DD>b<DT>c</DL><DD>d</DL>");
    expect(validArena(scopes)).toBeTrue();
    expect(scopes.nodes().stream().filter(n -> n.kind() == HtmlNodeKind.ELEMENT
        && List.of("li", "dt", "dd").contains(n.tag())).count()).toBe(7L);
  }

  static void rawModesUseAbsoluteSourceOffsetsAndPreserveSupplementaryText() {
    String source = "<TITLE>pre</TITLE>prefix<XMP>é😀</XMP>tail<LISTING>水</LISTING>end<PLAINTEXT>🛰";
    HtmlDocument document = HtmlTags1992.parse(source);
    expect(validArena(document)).toBeTrue();
    for (String[] expected : List.of(
        new String[] { "xmp", "é😀" },
        new String[] { "listing", "水" },
        new String[] { "plaintext", "🛰" })) {
      HtmlNode element = document.nodes().stream()
          .filter(node -> node.kind() == HtmlNodeKind.ELEMENT && node.tag().equals(expected[0]))
          .findFirst().orElseThrow();
      expect(element.firstChildIndex() >= 0).toBeTrue();
      expect(document.nodeAt(element.firstChildIndex()).text()).toBe(expected[1]);
      expect(document.nodeAt(element.firstChildIndex()).nextSiblingIndex()).toBe(-1);
    }
  }

  static void exactErrorOffsetsAndInputOutputSnapshots() {
    HistoricalWebException badAddress = thrown(HistoricalWebException.class, () -> Http09.encodeRequest(new byte[0]));
    expect(badAddress.kind()).toBe(HistoricalWebErrorKind.INVALID_ADDRESS);
    expect(badAddress.offset()).toBe(OptionalInt.empty());
    HistoricalWebException mismatch = thrown(HistoricalWebException.class, () -> Http09.parseRequest(ascii("GEt /x\n")));
    expect(mismatch.offset()).toBe(OptionalInt.of(2));
    HistoricalWebException shortPrefix = thrown(HistoricalWebException.class, () -> Http09.parseRequest(ascii("GE")));
    expect(shortPrefix.offset()).toBe(OptionalInt.of(2));
    expect(Http09.decodeResponse(new byte[] { 65, 0 })).toBe("A\u0000");
    thrown(NullPointerException.class, () -> Http09.encodeRequest(null));

    byte[] address = ascii("/snapshot");
    byte[] encoded = Http09.encodeRequest(address);
    address[0] = '!';
    expect(encoded).toEqual(ascii("GET /snapshot\r\n"));
    byte[] wire = ascii("GET /copy\n");
    byte[] parsed = Http09.parseRequest(wire);
    wire[4] = '!';
    expect(parsed).toEqual(ascii("/copy"));
  }
}
