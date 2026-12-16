package com.codingadventures.microbenchmark;

import com.codingadventures.jsonvalue.JsonValues;
import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;
import java.util.Map;

/**
 * Small helpers shared by the two test classes, which run on test-bootstrap's L0 runner.
 *
 * <p>Three jobs, none of them clever:
 *
 * <ul>
 *   <li>{@link #test} turns a plain method into a suite case: a failed assertion becomes a
 *       failing verdict, any other exception propagates and is reported as an error;
 *   <li>{@link #thrown} and {@link #equal} are the throw and equality checks, with an optional
 *       label that is prefixed to the failure so a loop over many inputs says which one broke;
 *   <li>{@link #parse}, {@link #write} and {@link #copy} stand in for the Jackson tree the tests
 *       used to edit: the in-repo json-value package parses text into plain, mutable
 *       {@code Map}/{@code List} values, and {@link #write} turns such a tree back into compact
 *       JSON text so a test can tamper with a report and replay it.
 * </ul>
 */
final class TestKit {
    private TestKit() {}

    static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (RuntimeException | Error e) {
                throw e;
            } catch (Throwable t) {
                throw new AssertionError(t);
            }
        });
    }

    static void check(boolean condition, String message) {
        if (!condition) throw new BootstrapAssertionError(message);
    }

    static void equal(Object expected, Object actual) { equal(expected, actual, ""); }

    /** Value equality; boxed numbers must have the same type, so pass {@code 1L} for a long. */
    static void equal(Object expected, Object actual, String label) {
        try {
            Expect.expect(actual).toBe(expected);
        } catch (BootstrapAssertionError e) {
            throw new BootstrapAssertionError(label.isEmpty() ? e.getMessage() : label + ": " + e.getMessage());
        }
    }

    static void near(double expected, double actual, double delta, String label) {
        check(Math.abs(expected - actual) <= delta, label + ": expected " + expected + " within " + delta + " of " + actual);
    }

    static <T extends Throwable> T thrown(Class<T> type, Expect.ThrowingRunnable action) { return thrown(type, "", action); }

    /** Runs the action, requires it to throw an instance of {@code type}, and returns what was thrown. */
    static <T extends Throwable> T thrown(Class<T> type, String label, Expect.ThrowingRunnable action) {
        String prefix = label.isEmpty() ? "" : label + ": ";
        Throwable caught = null;
        try {
            action.run();
        } catch (Throwable t) {
            caught = t;
        }
        if (caught == null) throw new BootstrapAssertionError(prefix + "expected " + type.getName() + ", but nothing was thrown");
        if (!type.isInstance(caught)) {
            throw new BootstrapAssertionError(prefix + "expected " + type.getName() + ", got " + caught);
        }
        return type.cast(caught);
    }

    /** Parses JSON text into mutable {@code LinkedHashMap} / {@code ArrayList} / String / Long / Double / Boolean / null. */
    static Object parse(String text) { return JsonValues.parseNative(text); }

    @SuppressWarnings("unchecked")
    static Map<String, Object> object(Object node) { return (Map<String, Object>) node; }

    @SuppressWarnings("unchecked")
    static List<Object> array(Object node) { return (List<Object>) node; }

    /** An independent copy of a parsed tree, so one test can derive many variants from one report. */
    static Object copy(Object node) { return parse(write(node)); }

    static String write(Object node) {
        StringBuilder out = new StringBuilder();
        write(node, out);
        return out.toString();
    }

    private static void write(Object node, StringBuilder out) {
        if (node == null) out.append("null");
        else if (node instanceof String s) string(s, out);
        else if (node instanceof Map<?, ?> map) {
            out.append('{');
            boolean first = true;
            for (Map.Entry<?, ?> entry : map.entrySet()) {
                if (!first) out.append(',');
                first = false;
                string((String) entry.getKey(), out);
                out.append(':');
                write(entry.getValue(), out);
            }
            out.append('}');
        } else if (node instanceof List<?> list) {
            out.append('[');
            for (int i = 0; i < list.size(); i++) {
                if (i > 0) out.append(',');
                write(list.get(i), out);
            }
            out.append(']');
        } else out.append(node); // Boolean, Long, BigInteger or Double: its text is already JSON
    }

    private static void string(String s, StringBuilder out) {
        out.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '"' || c == '\\') out.append('\\').append(c);
            else if (c < 0x20) out.append(String.format("\\u%04x", (int) c));
            else out.append(c);
        }
        out.append('"');
    }
}
