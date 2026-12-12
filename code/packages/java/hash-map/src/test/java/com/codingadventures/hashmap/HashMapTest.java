package com.codingadventures.hashmap;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

public final class HashMapTest {

    private HashMapTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "storesAndDeletesValues", HashMapTest::storesAndDeletesValues);
        test(suite, "preservesInsertionOrder", HashMapTest::preservesInsertionOrder);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(
                id,
                ctx -> {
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

    private static void storesAndDeletesValues() {
        HashMap<String, Integer> map = new HashMap<>();
        map.set("alpha", 1).set("beta", 2);

        expect(map.size()).toBe(2);
        expect(map.has("alpha")).toBeTrue();
        expect(map.get("beta")).toBe(2);
        expect(map.delete("alpha")).toBeTrue();
        expect(map.has("alpha")).toBeFalse();
    }

    private static void preservesInsertionOrder() {
        HashMap<String, Integer> map = new HashMap<>();
        map.set("alpha", 1).set("beta", 2).set("gamma", 3);

        expect(map.keys()).toEqual(List.of("alpha", "beta", "gamma"));
    }
}
