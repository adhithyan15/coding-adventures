package com.codingadventures.graph;

import java.math.BigDecimal;
import java.math.BigInteger;
import java.util.ArrayList;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * A package-private ingress boundary for a future synchronized graph owner.
 *
 * <p>Graph intentionally accepts arbitrary property objects. This helper is
 * separate so an opt-in owner can copy caller collections <em>before</em>
 * taking its monitor, then hold only values that cannot be mutated through a
 * caller reference. Neither Graph nor its public signature changes here.
 */
final class FrozenPropertyValues {
    private static final int MAX_DEPTH = 64;
    private static final int MAX_VISITS = 10_000;

    private FrozenPropertyValues() {}

    private static final class Budget {
        private int visits;

        private void visit() {
            if (++visits > MAX_VISITS) {
                throw new IllegalArgumentException("Graph property value budget exceeded");
            }
        }
    }

    static Map<String, Object> freezeProperties(Map<String, Object> properties) {
        if (properties == null) {
            return Collections.emptyMap();
        }
        @SuppressWarnings("unchecked")
        Map<String, Object> frozen = (Map<String, Object>) freeze(properties);
        return frozen;
    }

    static Object freeze(Object value) {
        // The identity map tracks only the current recursion path. A shared
        // acyclic child is legal, but copying it twice spends budget twice.
        return freeze(value, new IdentityHashMap<>(), new Budget(), 0);
    }

    private static Object freeze(Object value, IdentityHashMap<Object, Boolean> active,
            Budget budget, int depth) {
        if (depth > MAX_DEPTH) {
            throw new IllegalArgumentException("Graph property depth exceeded");
        }
        budget.visit();
        if (value == null) {
            return null;
        }
        Class<?> type = value.getClass();
        if (type == String.class || type == Boolean.class || type == Character.class
                || type == Byte.class || type == Short.class || type == Integer.class
                || type == Long.class || type == Float.class || type == Double.class
                || type == BigInteger.class || type == BigDecimal.class) {
            return value;
        }
        // Root container is level zero. A scalar may sit at depth 64 after
        // 64 containers, but even an empty 65th container is rejected.
        if (depth >= MAX_DEPTH) {
            throw new IllegalArgumentException("Graph property depth exceeded");
        }
        if (active.put(value, Boolean.TRUE) != null) {
            throw new IllegalArgumentException("Cyclic graph property value");
        }
        try {
            if (value instanceof Map<?, ?> map) {
                // Count keys as well as values. Otherwise a very wide map of
                // null values could bypass the output-size bound.
                Map<String, Object> copy = new LinkedHashMap<>();
                for (Map.Entry<?, ?> entry : map.entrySet()) {
                    budget.visit();
                    Object key = entry.getKey();
                    if (key != null && key.getClass() != String.class) {
                        throw new IllegalArgumentException("Graph property map keys must be strings or null");
                    }
                    copy.put((String) key, freeze(entry.getValue(), active, budget, depth + 1));
                }
                return Collections.unmodifiableMap(copy);
            }
            if (value instanceof List<?> list) {
                List<Object> copy = new ArrayList<>();
                for (Object element : list) {
                    copy.add(freeze(element, active, budget, depth + 1));
                }
                return Collections.unmodifiableList(copy);
            }
            if (value instanceof Set<?> set) {
                Set<Object> copy = new LinkedHashSet<>();
                for (Object element : set) {
                    copy.add(freeze(element, active, budget, depth + 1));
                }
                return Collections.unmodifiableSet(copy);
            }
            throw new IllegalArgumentException("Unsupported graph property value: " + type.getName());
        } finally {
            active.remove(value);
        }
    }
}
