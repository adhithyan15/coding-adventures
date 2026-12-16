package com.codingadventures.hashset;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

public final class HashSetTest {

    private HashSetTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "supportsMembershipAndRemoval", HashSetTest::supportsMembershipAndRemoval);
        add(suite, "supportsSetAlgebra", HashSetTest::supportsSetAlgebra);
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

    static void supportsMembershipAndRemoval() throws Exception {
        HashSet<String> set = new HashSet<>();
        set.add("alpha").add("beta");

        expect(set.contains("alpha")).toBeTrue();
        expect(set.size()).toBe(2);
        expect(set.remove("alpha")).toBeTrue();
        expect(set.contains("alpha")).toBeFalse();
    }

    static void supportsSetAlgebra() throws Exception {
        HashSet<String> left = new HashSet<>();
        left.add("alpha").add("beta");
        HashSet<String> right = new HashSet<>();
        right.add("beta").add("gamma");

        expect(left.union(right).size()).toBe(3);
        expect(left.intersection(right).size()).toBe(1);
        expect(left.difference(right).contains("alpha")).toBeTrue();
    }
}
