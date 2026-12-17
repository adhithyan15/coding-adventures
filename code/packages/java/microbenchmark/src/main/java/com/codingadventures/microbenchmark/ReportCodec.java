package com.codingadventures.microbenchmark;

import com.codingadventures.jsonvalue.JsonArray;
import com.codingadventures.jsonvalue.JsonNull;
import com.codingadventures.jsonvalue.JsonNumber;
import com.codingadventures.jsonvalue.JsonObject;
import com.codingadventures.jsonvalue.JsonString;
import com.codingadventures.jsonvalue.JsonValue;
import com.codingadventures.jsonvalue.JsonValueError;
import com.codingadventures.jsonvalue.JsonValues;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.CharBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/** Exact signed-64-bit JSON encoder and defensive report replay validator. */
public final class ReportCodec {
    private ReportCodec() {}
    static final int MAXIMUM_JSON_BYTES = 4 * 1024 * 1024;
    private static final int MAXIMUM_JSON_NODES = 65_536;
    // Valid JSON needs at most five tokens per value; see rejectTooManyValues.
    private static final long MAXIMUM_JSON_TOKENS = 5L * MAXIMUM_JSON_NODES + 8;
    // json-value refuses number literals longer than this.
    private static final int MAXIMUM_NUMBER_LENGTH = 4_300;
    private static final Set<String> TOP_KEYS = Set.of("workload", "invocation", "revision", "runtime", "os", "arch", "config", "batch_size", "pairs", "analysis");
    private static final Set<String> CONFIG_KEYS = Set.of("pairs", "confidence_percent", "minimum_factor", "seed", "target_ns", "max_batch");

    static Map<String, Object> toDocument(Report report, List<String> invocation,
                                          String revision, String runtime, String os, String arch) {
        Map<String, Object> root = new LinkedHashMap<>();
        root.put("workload", "indexed-array-sum-4096");
        root.put("invocation", List.copyOf(invocation));
        root.put("revision", revision); root.put("runtime", runtime); root.put("os", os); root.put("arch", arch);
        Map<String, Object> config = new LinkedHashMap<>();
        config.put("pairs", report.config().pairs()); config.put("confidence_percent", report.config().confidencePercent());
        config.put("minimum_factor", report.config().minimumFactor()); config.put("seed", report.config().seed());
        config.put("target_ns", report.config().targetNs()); config.put("max_batch", report.config().maxBatch());
        root.put("config", config);
        root.put("batch_size", report.batchSize());
        List<Map<String, Object>> rows = new ArrayList<>();
        for (Pair pair : report.pairs()) {
            Map<String, Object> row = new LinkedHashMap<>();
            row.put("baseline_ns", pair.baselineNs()); row.put("candidate_ns", pair.candidateNs()); row.put("order", pair.order());
            rows.add(row);
        }
        root.put("pairs", rows);
        Analysis a = report.analysis();
        Map<String, Object> analysis = new LinkedHashMap<>();
        analysis.put("ratio", a.ratio());
        analysis.put("interval", a.hasInterval() ? List.of(a.low(), a.high()) : null);
        analysis.put("verdict", a.verdict());
        root.put("analysis", analysis);
        return root;
    }

    public static String toJson(Report report, List<String> invocation, String revision,
                                String runtime, String os, String arch) {
        StringBuilder out = new StringBuilder();
        write(toDocument(report, invocation, revision, runtime, os, arch), 0, out);
        return out.append('\n').toString();
    }

    // ---- Writer ----------------------------------------------------------------
    //
    // Reports are written in the layout Jackson's DefaultPrettyPrinter produced, because
    // that is what every report written so far looks like (and what a diff of two
    // reports is read against). json-serializer prints a different, equally valid
    // layout, so this small writer keeps the published bytes stable:
    //
    //   objects   one member per line, two spaces per object level, `"key" : value`
    //   arrays    on one line, `[ a, b ]`, `[ ]` when empty (arrays add no indent)
    //   doubles   Double.toString text (`1.0E-5`, upper-case E); NaN/Infinity are quoted
    //   strings   quote, backslash and controls are escaped (b f n r t short forms, others as
    //             a four-digit UPPER-case hex escape such as backslash-u-001F); everything
    //             else, the slash and DEL included, is written raw
    //
    // Only the value kinds a report contains are supported: non-empty Map, List, String,
    // Integer, Long, Double and null.
    private static void write(Object value, int level, StringBuilder out) {
        if (value == null) {
            out.append("null");
        } else if (value instanceof String text) {
            writeString(text, out);
        } else if (value instanceof Double number) {
            if (Double.isFinite(number)) out.append(number); else writeString(number.toString(), out);
        } else if (value instanceof Map<?, ?> map) {
            out.append('{');
            String separator = "\n";
            for (Map.Entry<?, ?> entry : map.entrySet()) {
                out.append(separator).append("  ".repeat(level + 1));
                writeString((String) entry.getKey(), out);
                out.append(" : ");
                write(entry.getValue(), level + 1, out);
                separator = ",\n";
            }
            out.append('\n').append("  ".repeat(level)).append('}');
        } else if (value instanceof List<?> list) {
            if (list.isEmpty()) { out.append("[ ]"); return; }
            out.append("[ ");
            String separator = "";
            for (Object element : list) {
                out.append(separator);
                write(element, level, out);
                separator = ", ";
            }
            out.append(" ]");
        } else {
            out.append(value); // Integer and Long: plain digits
        }
    }

    private static void writeString(String text, StringBuilder out) {
        out.append('"');
        for (int index = 0; index < text.length(); index++) {
            char character = text.charAt(index);
            switch (character) {
                case '"' -> out.append("\\\"");
                case '\\' -> out.append("\\\\");
                case '\b' -> out.append("\\b");
                case '\f' -> out.append("\\f");
                case '\n' -> out.append("\\n");
                case '\r' -> out.append("\\r");
                case '\t' -> out.append("\\t");
                default -> {
                    if (character < 0x20) out.append(String.format("\\u%04X", (int) character));
                    else out.append(character);
                }
            }
        }
        out.append('"');
    }

    /** Validates metadata, exact integer ranges, schedule balance, and recomputed analysis. */
    public static Report replay(String text) {
        checkTextSize(text);
        JsonValue root = parse(text);
        require(root instanceof JsonObject, "report must be an object");
        validateNodeBudget(root);
        Set<String> keys = fieldNames(root);
        Set<String> expected = new LinkedHashSet<>(TOP_KEYS);
        if (keys.contains("profile")) expected.add("profile");
        require(keys.equals(expected), "report fields do not match the portable schema");
        String workload = metadataString(root, "workload");
        require(isValidWorkload(workload), "workload must contain a non-ASCII-whitespace character and no NUL");
        require(child(root, "invocation") instanceof JsonArray, "invocation must be an array");
        for (JsonValue item : ((JsonArray) child(root, "invocation")).elements()) {
            require(item instanceof JsonString, "invocation entries must be strings");
            require(!((JsonString) item).value().contains("\0"), "invocation entries must not contain NUL");
        }
        for (String name : List.of("revision", "runtime", "os", "arch")) metadataString(root, name);
        if (keys.contains("profile")) metadataString(root, "profile");

        JsonValue cfg = child(root, "config");
        require(cfg instanceof JsonObject && fieldNames(cfg).equals(CONFIG_KEYS), "invalid config fields");
        Config config = new Config(integer(cfg, "pairs", 1, 10_000), integer(cfg, "confidence_percent", 1, 99),
                number(cfg, "minimum_factor"), integer64(cfg, "seed", Long.MIN_VALUE, Long.MAX_VALUE),
                integer64(cfg, "target_ns", 1, Long.MAX_VALUE), integer64(cfg, "max_batch", 1, Long.MAX_VALUE));
        config.validate();
        long batchSize = integer64(root, "batch_size", 1, config.maxBatch());
        JsonValue rowsNode = child(root, "pairs");
        require(rowsNode instanceof JsonArray && ((JsonArray) rowsNode).elements().size() == config.pairs(), "pair count does not match config");
        List<JsonValue> rows = ((JsonArray) rowsNode).elements();
        List<Pair> pairs = new ArrayList<>(rows.size());
        int baseFirst = 0;
        for (JsonValue row : rows) {
            require(row instanceof JsonObject && fieldNames(row).equals(Set.of("baseline_ns", "candidate_ns", "order")), "invalid pair fields");
            String order = string(row, "order");
            if ("baseline-first".equals(order)) baseFirst++;
            pairs.add(new Pair(integer64(row, "baseline_ns", 1, Long.MAX_VALUE), integer64(row, "candidate_ns", 1, Long.MAX_VALUE), order));
        }
        require(baseFirst == (config.pairs() + 1) / 2, "pair order schedule is unbalanced");
        Analysis expectedAnalysis = Microbenchmark.analyze(pairs, config.confidencePercent(), config.minimumFactor());
        validateAnalysis(child(root, "analysis"), expectedAnalysis);
        return new Report(config, batchSize, pairs, expectedAnalysis);
    }

    // ---- Reading -----------------------------------------------------------------
    //
    // The reader is json-value (RFC 8259, depth capped at JsonValues.MAX_DEPTH = 128, number
    // literals capped at 4,300 characters, one document and nothing after it), plus a
    // duplicate-key check, because json-value keeps the last of two equal keys silently and a
    // report that says "seed" twice is ambiguous rather than merely redundant.

    private static JsonValue parse(String text) {
        // Count values before building anything: json-value's grammar parser spends far more memory per
        // value (tokens, AST, memo table) than the node budget below allows for, so a 4 MB run of "1,"
        // must be refused here, not after it has exhausted the heap.
        rejectTooManyValues(text);
        JsonValue root;
        try {
            root = JsonValues.parse(text);
        } catch (JsonValueError e) {
            throw new IllegalArgumentException("invalid JSON report", e);
        }
        rejectDuplicateKeys(text);
        return root;
    }

    /**
     * Counts the values in the text in one pass, without parsing, and throws past MAXIMUM_JSON_NODES.
     * Outside strings, every value is the root, the member after a ':', an element after a ',' inside
     * an array, or the first element right after a '['. The count is exact for valid JSON and, because
     * only valid JSON gets past the parser, never lower than the number of nodes validateNodeBudget
     * would see. Strings are skipped by hand (a backslash hides the next character).
     *
     * <p>Counting values alone is not enough: text that is not valid JSON, such as four million commas
     * or "1 1 1 ...", holds almost no values by this count, yet json-value's lexer would still build a
     * token for every piece before the parser rejected it. So the same pass also counts tokens (each
     * string, each structural character, each run of other non-space characters) and refuses more than
     * MAXIMUM_JSON_TOKENS. Valid JSON needs at most five tokens per value (key, ':', both brackets of an
     * empty container, ','), so that bound never refuses a report the value budget would accept.
     *
     * <p>The token count assumes each run of other characters is one lexer token, which holds only for
     * a JSON literal: the lexer would split "truetrue..." or "1-1-..." into millions of tokens. So every
     * run is checked against the literal grammar as soon as it ends (requireJsonLiteral); anything else
     * is not valid JSON and is refused here, before json-value sees it.
     */
    private static void rejectTooManyValues(String text) {
        StringBuilder open = new StringBuilder(); // one char per open container: '[' or '{'
        long values = 1;
        long tokens = 0;
        int bareStart = -1; // where the current run of non-space, non-structural characters began, or -1
        boolean firstElement = false; // the previous significant character was '['
        for (int index = 0; index < text.length(); index++) {
            char character = text.charAt(index);
            boolean structural = character == '"' || character == '[' || character == ']' || character == '{'
                || character == '}' || character == ',' || character == ':';
            boolean whitespace = character == ' ' || character == '\t' || character == '\n' || character == '\r';
            if (structural || whitespace) {
                if (bareStart >= 0) requireJsonLiteral(text, bareStart, index);
                bareStart = -1;
                if (whitespace) continue;
                tokens++;
            } else if (bareStart < 0) {
                bareStart = index;
                tokens++;
            }
            if (firstElement && character != ']') values++;
            firstElement = character == '[';
            if (character == '"') {
                index++;
                while (index < text.length() && text.charAt(index) != '"') index += text.charAt(index) == '\\' ? 2 : 1;
            } else if (character == '[' || character == '{') {
                open.append(character);
            } else if (character == ']' || character == '}') {
                if (open.length() > 0) open.setLength(open.length() - 1);
            } else if (character == ':') {
                values++;
            } else if (character == ',' && open.length() > 0 && open.charAt(open.length() - 1) == '[') {
                values++;
            }
            if (values > MAXIMUM_JSON_NODES || tokens > MAXIMUM_JSON_TOKENS) {
                throw new IllegalArgumentException("report exceeds the JSON value limit");
            }
        }
        if (bareStart >= 0) requireJsonLiteral(text, bareStart, text.length());
    }

    /**
     * Throws unless text[start, end) is one JSON literal: true, false, null, or a number
     * -?(0|[1-9][0-9]*)(.[0-9]+)?([eE][+-]?[0-9]+)? of at most MAXIMUM_NUMBER_LENGTH characters
     * (json-value's own cap). Checked by hand in one pass, so a 4 MB run costs linear time.
     */
    private static void requireJsonLiteral(String text, int start, int end) {
        int length = end - start;
        if (length == 4 && (text.startsWith("true", start) || text.startsWith("null", start))) return;
        if (length == 5 && text.startsWith("false", start)) return;
        if (length > MAXIMUM_NUMBER_LENGTH) throw new IllegalArgumentException("invalid JSON report");
        int index = start;
        if (index < end && text.charAt(index) == '-') index++;
        if (index < end && text.charAt(index) == '0') {
            index++;
        } else {
            int from = index;
            index = skipDigits(text, index, end);
            if (index == from) throw new IllegalArgumentException("invalid JSON report");
        }
        if (index < end && text.charAt(index) == '.') {
            int from = ++index;
            index = skipDigits(text, index, end);
            if (index == from) throw new IllegalArgumentException("invalid JSON report");
        }
        if (index < end && (text.charAt(index) == 'e' || text.charAt(index) == 'E')) {
            index++;
            if (index < end && (text.charAt(index) == '+' || text.charAt(index) == '-')) index++;
            int from = index;
            index = skipDigits(text, index, end);
            if (index == from) throw new IllegalArgumentException("invalid JSON report");
        }
        if (index != end) throw new IllegalArgumentException("invalid JSON report");
    }

    private static int skipDigits(String text, int index, int end) {
        while (index < end && text.charAt(index) >= '0' && text.charAt(index) <= '9') index++;
        return index;
    }

    /**
     * Throws if any object in already-valid JSON text repeats a key. It walks the text once,
     * keeping one key set per open object. Strings are skipped by hand (a backslash hides the
     * next character), and a string is a key exactly when it follows "{" or "," inside an object.
     * Keys with escapes are decoded inline so that "a" and "\u0061" count as the same key.
     */
    private static void rejectDuplicateKeys(String text) {
        List<Set<String>> open = new ArrayList<>(); // one entry per open container; null for an array
        boolean expectKey = false;
        for (int index = 0; index < text.length(); index++) {
            char character = text.charAt(index);
            if (character == '{') { open.add(new HashSet<>()); expectKey = true; }
            else if (character == '[') { open.add(null); expectKey = false; }
            else if (character == '}' || character == ']') { open.remove(open.size() - 1); expectKey = false; }
            else if (character == ',') expectKey = !open.isEmpty() && open.get(open.size() - 1) != null;
            else if (character == '"') {
                int end = index + 1;
                boolean escaped = false;
                while (text.charAt(end) != '"') { if (text.charAt(end) == '\\') { escaped = true; end++; } end++; }
                if (expectKey) {
                    String key = escaped ? unescape(text, index + 1, end) : text.substring(index + 1, end);
                    require(open.get(open.size() - 1).add(key), "duplicate JSON object key");
                    expectKey = false;
                }
                index = end;
            }
        }
    }

    /** Decodes the RFC 8259 escapes of an already-validated string body. */
    private static String unescape(String text, int from, int to) {
        StringBuilder out = new StringBuilder(to - from);
        for (int index = from; index < to; index++) {
            char character = text.charAt(index);
            if (character != '\\') { out.append(character); continue; }
            char escape = text.charAt(++index);
            switch (escape) {
                case 'b' -> out.append('\b');
                case 'f' -> out.append('\f');
                case 'n' -> out.append('\n');
                case 'r' -> out.append('\r');
                case 't' -> out.append('\t');
                case 'u' -> { out.append((char) Integer.parseInt(text, index + 1, index + 5, 16)); index += 4; }
                default -> out.append(escape); // quote, backslash, slash
            }
        }
        return out.toString();
    }

    /** Reads at most the replay byte budget from a caller-selected report path. */
    static String readFile(Path path) throws IOException {
        try (InputStream input = Files.newInputStream(path)) {
            byte[] bytes = input.readNBytes(MAXIMUM_JSON_BYTES + 1);
            require(bytes.length <= MAXIMUM_JSON_BYTES, "report exceeds the 4 MiB JSON limit");
            try {
                return StandardCharsets.UTF_8.newDecoder()
                        .onMalformedInput(CodingErrorAction.REPORT)
                        .onUnmappableCharacter(CodingErrorAction.REPORT)
                        .decode(ByteBuffer.wrap(bytes)).toString();
            } catch (CharacterCodingException e) {
                throw new IllegalArgumentException("report must be valid UTF-8", e);
            }
        }
    }

    private static void checkTextSize(String text) {
        require(text != null, "report JSON must not be null");
        if (text.length() > MAXIMUM_JSON_BYTES) throw new IllegalArgumentException("report exceeds the 4 MiB JSON limit");
        try {
            ByteBuffer encoded = StandardCharsets.UTF_8.newEncoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .encode(CharBuffer.wrap(text));
            require(encoded.remaining() <= MAXIMUM_JSON_BYTES, "report exceeds the 4 MiB JSON limit");
        } catch (CharacterCodingException e) {
            throw new IllegalArgumentException("report JSON must be valid Unicode", e);
        }
    }

    private static void validateNodeBudget(JsonValue root) {
        List<JsonValue> pending = new ArrayList<>();
        pending.add(root);
        int nodes = 0;
        while (!pending.isEmpty()) {
            JsonValue node = pending.remove(pending.size() - 1);
            if (++nodes > MAXIMUM_JSON_NODES) throw new IllegalArgumentException("report exceeds the JSON value limit");
            for (JsonValue next : children(node)) {
                if (nodes + pending.size() >= MAXIMUM_JSON_NODES)
                    throw new IllegalArgumentException("report exceeds the JSON value limit");
                pending.add(next);
            }
        }
    }

    private static Iterable<JsonValue> children(JsonValue node) {
        if (node instanceof JsonObject object) return object.pairs().values();
        if (node instanceof JsonArray array) return array.elements();
        return List.of();
    }

    private static void validateAnalysis(JsonValue node, Analysis want) {
        require(node instanceof JsonObject && fieldNames(node).equals(Set.of("ratio", "interval", "verdict")), "invalid analysis fields");
        double ratio = number(node, "ratio");
        require(Double.doubleToLongBits(ratio) == Double.doubleToLongBits(want.ratio()), "analysis ratio does not match raw pairs");
        require(want.verdict().equals(string(node, "verdict")), "analysis verdict does not match raw pairs");
        JsonValue interval = child(node, "interval");
        if (!want.hasInterval()) require(interval instanceof JsonNull, "analysis interval should be null");
        else require(interval instanceof JsonArray pair && pair.elements().size() == 2
                && pair.elements().get(0) instanceof JsonNumber low && pair.elements().get(1) instanceof JsonNumber high
                && Double.doubleToLongBits(low.doubleValue()) == Double.doubleToLongBits(want.low())
                && Double.doubleToLongBits(high.doubleValue()) == Double.doubleToLongBits(want.high()), "analysis interval does not match raw pairs");
    }
    /** The member of an object, or null when the node is not an object or has no such member. */
    private static JsonValue child(JsonValue node, String key) { return node instanceof JsonObject object ? object.get(key) : null; }
    private static Set<String> fieldNames(JsonValue node) { return new LinkedHashSet<>(((JsonObject) node).pairs().keySet()); }
    private static boolean isValidWorkload(String workload) {
        if (workload.indexOf('\0') >= 0) return false;
        boolean hasNonWhitespace = false;
        for (int index = 0; index < workload.length(); index++) {
            char character = workload.charAt(index);
            if (Character.isHighSurrogate(character)) {
                if (index + 1 >= workload.length() || !Character.isLowSurrogate(workload.charAt(index + 1))) return false;
                index++;
                hasNonWhitespace = true;
            } else if (Character.isLowSurrogate(character)) {
                return false;
            } else if (character != ' ' && (character < '\t' || character > '\r')) {
                hasNonWhitespace = true;
            }
        }
        return hasNonWhitespace;
    }
    private static String string(JsonValue node, String key) { JsonValue value = child(node, key); require(value instanceof JsonString, key + " must be a string"); return ((JsonString) value).value(); }
    private static String metadataString(JsonValue node, String key) {
        String value = string(node, key);
        require(!value.isEmpty(), key + " must not be empty");
        require(!value.contains("\0"), key + " must not contain NUL");
        return value;
    }
    /** Integers that do not fit a signed 64-bit long are BigInteger in json-value; decimals are Double. */
    private static long integer64(JsonValue node, String key, long min, long max) {
        JsonValue value = child(node, key);
        require(value instanceof JsonNumber number && number.value() instanceof Long, key + " must be an exact signed 64-bit integer");
        long result = (Long) ((JsonNumber) value).value(); require(result >= min && result <= max, key + " is outside its allowed range"); return result;
    }
    private static int integer(JsonValue node, String key, int min, int max) { long n = integer64(node, key, min, max); return (int)n; }
    private static double number(JsonValue node, String key) { JsonValue value = child(node, key); require(value instanceof JsonNumber number && Double.isFinite(number.doubleValue()), key + " must be a finite number"); return ((JsonNumber) value).doubleValue(); }
    private static void require(boolean condition, String message) { if (!condition) throw new IllegalArgumentException(message); }
}
