package com.codingadventures.markovchain;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Deque;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/** Pure deterministic DT28 order-k Markov chain with injected-draw sampling. */
public final class MarkovChain {
    private final int order;
    private final double smoothing;
    private final LinkedHashSet<String> stateOrder = new LinkedHashSet<>();
    private final Map<List<String>, Map<String, Integer>> transitions = new HashMap<>();

    public MarkovChain(int order, double smoothing) {
        this(order, smoothing, List.of());
    }

    public MarkovChain(int order, double smoothing, List<String> initialStates) {
        if (order < Constants.MIN_ORDER || order > Constants.MAX_ORDER) {
            throw new MarkovChainException.InvalidOrderException();
        }
        if (!Double.isFinite(smoothing)
                || smoothing < Constants.MIN_SMOOTHING
                || smoothing > Constants.MAX_SMOOTHING) {
            throw new MarkovChainException.InvalidSmoothingException();
        }
        if (initialStates == null) {
            throw new MarkovChainException.UnknownStateException();
        }
        LinkedHashSet<String> staged = new LinkedHashSet<>();
        for (String s : initialStates) {
            if (s == null) {
                throw new MarkovChainException.UnknownStateException();
            }
            if (!staged.contains(s) && staged.size() >= Constants.MAX_STATES) {
                throw new MarkovChainException.ResourceLimitExceededException();
            }
            staged.add(s);
        }
        this.order = order;
        this.smoothing = smoothing;
        this.stateOrder.addAll(staged);
    }

    public int order() {
        return order;
    }

    public double smoothing() {
        return smoothing;
    }

    public List<String> states() {
        return List.copyOf(stateOrder);
    }

    public void train(List<String> tokens) {
        if (tokens == null) {
            throw new MarkovChainException.UnknownStateException();
        }
        if (tokens.size() > Constants.MAX_SEQUENCE_LENGTH) {
            throw new MarkovChainException.ResourceLimitExceededException();
        }
        for (String t : tokens) {
            if (t == null) {
                throw new MarkovChainException.UnknownStateException();
            }
        }
        if (tokens.size() < order + 1) {
            throw new MarkovChainException.SeedTooShortException();
        }

        // Atomically validate MAX_STATES and MAX_CONTEXTS before mutating internal maps.
        Set<String> newStates = new HashSet<>();
        Set<List<String>> newContexts = new HashSet<>();
        for (String t : tokens) {
            if (!stateOrder.contains(t) && newStates.add(t)) {
                if (stateOrder.size() + newStates.size() > Constants.MAX_STATES) {
                    throw new MarkovChainException.ResourceLimitExceededException();
                }
            }
        }
        for (int i = 0; i <= tokens.size() - order - 1; i++) {
            List<String> ctx = List.copyOf(tokens.subList(i, i + order));
            if (!transitions.containsKey(ctx) && newContexts.add(ctx)) {
                if (transitions.size() + newContexts.size() > Constants.MAX_CONTEXTS) {
                    throw new MarkovChainException.ResourceLimitExceededException();
                }
            }
        }

        stateOrder.addAll(tokens);
        for (int i = 0; i <= tokens.size() - order - 1; i++) {
            List<String> ctx = List.copyOf(tokens.subList(i, i + order));
            String next = tokens.get(i + order);
            transitions.computeIfAbsent(ctx, k -> new HashMap<>()).merge(next, 1, Integer::sum);
        }
    }

    public void trainString(String text) {
        if (text == null) {
            throw new MarkovChainException.UnknownStateException();
        }
        train(splitCodePoints(text));
    }

    public Map<String, Double> rowDistribution(List<String> context) {
        List<String> ctx = validateContext(context);
        Map<String, Integer> counts = transitions.get(ctx);
        LinkedHashMap<String, Double> out = new LinkedHashMap<>();

        if (counts == null) {
            if (smoothing > Constants.MIN_SMOOTHING
                    && order == Constants.MIN_ORDER
                    && !stateOrder.isEmpty()
                    && stateOrder.containsAll(ctx)) {
                double p = 1.0 / stateOrder.size();
                List<String> sortedStates = new ArrayList<>(stateOrder);
                sortedStates.sort(MarkovChain::compareUnicodeScalars);
                for (String s : sortedStates) {
                    out.put(s, p);
                }
            }
            return Collections.unmodifiableMap(out);
        }

        double total = 0.0;
        for (int c : counts.values()) {
            total += c;
        }
        if (smoothing == Constants.MIN_SMOOTHING) {
            List<String> keys = new ArrayList<>(counts.keySet());
            keys.sort(MarkovChain::compareUnicodeScalars);
            for (String k : keys) {
                out.put(k, counts.get(k) / total);
            }
            return Collections.unmodifiableMap(out);
        }

        double denom = total + smoothing * stateOrder.size();
        List<String> sortedStates = new ArrayList<>(stateOrder);
        sortedStates.sort(MarkovChain::compareUnicodeScalars);
        for (String s : sortedStates) {
            int c = counts.getOrDefault(s, 0);
            out.put(s, (c + smoothing) / denom);
        }
        return Collections.unmodifiableMap(out);
    }

    public Map<List<String>, Map<String, Double>> transitionMatrix() {
        List<List<String>> contexts = activeContexts();
        LinkedHashMap<List<String>, Map<String, Double>> matrix = new LinkedHashMap<>();
        for (List<String> ctx : contexts) {
            Map<String, Double> row = rowDistribution(ctx);
            if (!row.isEmpty()) {
                matrix.put(ctx, row);
            }
        }
        return Collections.unmodifiableMap(matrix);
    }

    private List<List<String>> activeContexts() {
        List<List<String>> vertices = new ArrayList<>();
        if (order == Constants.MIN_ORDER) {
            for (String s : stateOrder) {
                vertices.add(List.of(s));
            }
        } else {
            vertices.addAll(transitions.keySet());
        }
        vertices.sort(MarkovChain::compareContexts);
        return vertices;
    }

    public double probability(List<String> context, String target) {
        if (target == null) {
            throw new MarkovChainException.UnknownStateException();
        }
        return rowDistribution(context).getOrDefault(target, 0.0);
    }

    public String nextStateWithDraw(List<String> context, double draw) {
        validateDraw(draw);
        Map<String, Double> row = rowDistribution(context);
        if (row.isEmpty()) {
            throw new MarkovChainException.UnknownStateException();
        }
        double cum = 0.0;
        String last = null;
        for (Map.Entry<String, Double> entry : row.entrySet()) {
            last = entry.getKey();
            cum += entry.getValue();
            if (draw < cum) {
                return entry.getKey();
            }
        }
        return last;
    }

    public List<String> generateWithDraws(List<String> seed, int targetLength, List<Double> draws) {
        if (targetLength < Constants.MIN_LENGTH) {
            throw new MarkovChainException.InvalidLengthException();
        }
        if (targetLength > Constants.MAX_GENERATE_LENGTH) {
            throw new MarkovChainException.ResourceLimitExceededException();
        }
        if (seed == null) {
            throw new MarkovChainException.UnknownStateException();
        }
        if (seed.size() > Constants.MAX_SEQUENCE_LENGTH) {
            throw new MarkovChainException.ResourceLimitExceededException();
        }
        for (String s : seed) {
            if (s == null) {
                throw new MarkovChainException.UnknownStateException();
            }
        }
        if (seed.size() < order) {
            throw new MarkovChainException.SeedTooShortException();
        }
        if (targetLength == 0) {
            return List.of();
        }
        List<String> initCtx = List.copyOf(seed.subList(seed.size() - order, seed.size()));
        if (rowDistribution(initCtx).isEmpty()) {
            throw new MarkovChainException.UnknownStateException();
        }
        if (targetLength <= seed.size()) {
            return List.copyOf(seed.subList(0, targetLength));
        }
        int needed = targetLength - seed.size();
        if (draws == null || draws.size() < needed) {
            throw new MarkovChainException.InvalidDrawException();
        }
        List<String> out = new ArrayList<>(seed);
        for (int i = 0; i < needed; i++) {
            Double d = draws.get(i);
            if (d == null) {
                throw new MarkovChainException.InvalidDrawException();
            }
            List<String> ctx = List.copyOf(out.subList(out.size() - order, out.size()));
            out.add(nextStateWithDraw(ctx, d));
        }
        return List.copyOf(out);
    }

    public String generateStringWithDraws(String seed, int targetLength, List<Double> draws) {
        if (seed == null) {
            throw new MarkovChainException.UnknownStateException();
        }
        List<String> generated = generateWithDraws(splitCodePoints(seed), targetLength, draws);
        StringBuilder sb = new StringBuilder();
        for (String tok : generated) {
            sb.append(tok);
        }
        return sb.toString();
    }

    public Map<List<String>, Double> stationaryContextDistribution() {
        List<List<String>> vertices = activeContexts();
        if (vertices.isEmpty()) {
            throw new MarkovChainException.NotErgodicException();
        }
        int n = vertices.size();
        Map<List<String>, Integer> indexByCtx = new HashMap<>(n * 2);
        for (int i = 0; i < n; i++) {
            indexByCtx.put(vertices.get(i), i);
        }

        double[][] matrix = new double[n][n];
        List<List<Integer>> fwdAdj = new ArrayList<>(n);
        List<List<Integer>> revAdj = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            fwdAdj.add(new ArrayList<>());
            revAdj.add(new ArrayList<>());
        }

        for (int u = 0; u < n; u++) {
            List<String> ctx = vertices.get(u);
            Map<String, Double> row = rowDistribution(ctx);
            if (row.isEmpty()) {
                throw new MarkovChainException.NotErgodicException();
            }
            double sum = 0.0;
            for (Map.Entry<String, Double> entry : row.entrySet()) {
                double p = entry.getValue();
                sum += p;
                if (p > 0.0) {
                    List<String> nextCtx = shiftContext(ctx, entry.getKey());
                    Integer v = indexByCtx.get(nextCtx);
                    if (v == null) {
                        throw new MarkovChainException.NotErgodicException();
                    }
                    matrix[u][v] += p;
                    fwdAdj.get(u).add(v);
                    revAdj.get(v).add(u);
                }
            }
            if (Math.abs(sum - 1.0) > Constants.ROW_SUM_TOLERANCE) {
                throw new MarkovChainException.NotErgodicException();
            }
        }

        int[] levels = bfsLevels(fwdAdj, n);
        for (int lvl : levels) {
            if (lvl < 0) {
                throw new MarkovChainException.NotErgodicException();
            }
        }
        int[] revLevels = bfsLevels(revAdj, n);
        for (int lvl : revLevels) {
            if (lvl < 0) {
                throw new MarkovChainException.NotErgodicException();
            }
        }

        int period = 0;
        for (int u = 0; u < n; u++) {
            for (int v : fwdAdj.get(u)) {
                int diff = Math.abs(levels[u] + 1 - levels[v]);
                period = gcd(period, diff);
            }
        }
        if (period != Constants.APERIODIC_PERIOD) {
            throw new MarkovChainException.NotErgodicException();
        }

        double[] pi = new double[n];
        Arrays.fill(pi, 1.0 / n);
        double[] next = new double[n];
        boolean converged = false;
        for (int iter = 0; iter < Constants.MAX_POWER_ITERATIONS; iter++) {
            Arrays.fill(next, 0.0);
            for (int u = 0; u < n; u++) {
                double pu = pi[u];
                for (int v = 0; v < n; v++) {
                    next[v] += pu * matrix[u][v];
                }
            }
            double maxDiff = 0.0;
            for (int i = 0; i < n; i++) {
                maxDiff = Math.max(maxDiff, Math.abs(next[i] - pi[i]));
            }
            double[] tmp = pi;
            pi = next;
            next = tmp;
            if (maxDiff < Constants.CONVERGENCE_TOLERANCE) {
                converged = true;
                break;
            }
        }
        if (!converged) {
            throw new MarkovChainException.NotErgodicException();
        }

        LinkedHashMap<List<String>, Double> result = new LinkedHashMap<>();
        for (int i = 0; i < n; i++) {
            result.put(vertices.get(i), pi[i]);
        }
        return Collections.unmodifiableMap(result);
    }

    public Map<String, Double> stationaryDistribution() {
        if (order != 1) {
            throw new MarkovChainException.InvalidOrderException();
        }
        Map<List<String>, Double> ctxDist = stationaryContextDistribution();
        LinkedHashMap<String, Double> result = new LinkedHashMap<>();
        for (Map.Entry<List<String>, Double> entry : ctxDist.entrySet()) {
            result.put(entry.getKey().get(0), entry.getValue());
        }
        return Collections.unmodifiableMap(result);
    }

    private List<String> validateContext(List<String> context) {
        if (context == null) {
            throw new MarkovChainException.UnknownStateException();
        }
        if (context.size() < order) {
            throw new MarkovChainException.SeedTooShortException();
        }
        if (context.size() > order) {
            throw new MarkovChainException.UnknownStateException();
        }
        for (String s : context) {
            if (s == null) {
                throw new MarkovChainException.UnknownStateException();
            }
        }
        return List.copyOf(context);
    }

    private static void validateDraw(double draw) {
        if (!Double.isFinite(draw)
                || draw < Constants.MIN_DRAW
                || draw >= Constants.MAX_DRAW_EXCLUSIVE) {
            throw new MarkovChainException.InvalidDrawException();
        }
    }

    private static List<String> shiftContext(List<String> ctx, String nextState) {
        List<String> shifted = new ArrayList<>(ctx.size());
        for (int i = 1; i < ctx.size(); i++) {
            shifted.add(ctx.get(i));
        }
        shifted.add(nextState);
        return List.copyOf(shifted);
    }

    private static int[] bfsLevels(List<List<Integer>> adj, int n) {
        int[] dist = new int[n];
        Arrays.fill(dist, -1);
        Deque<Integer> q = new ArrayDeque<>();
        dist[0] = 0;
        q.add(0);
        while (!q.isEmpty()) {
            int u = q.poll();
            for (int v : adj.get(u)) {
                if (dist[v] < 0) {
                    dist[v] = dist[u] + 1;
                    q.add(v);
                }
            }
        }
        return dist;
    }

    private static int gcd(int a, int b) {
        int x = Math.abs(a);
        int y = Math.abs(b);
        while (y != 0) {
            int t = x % y;
            x = y;
            y = t;
        }
        return x;
    }

    static List<String> splitCodePoints(String text) {
        List<String> out = new ArrayList<>();
        int i = 0;
        int n = text.length();
        while (i < n) {
            int cp = text.codePointAt(i);
            out.add(Character.toString(cp));
            i += Character.charCount(cp);
        }
        return out;
    }

    static int compareUnicodeScalars(String a, String b) {
        int i = 0;
        int j = 0;
        while (i < a.length() && j < b.length()) {
            int ca = a.codePointAt(i);
            int cb = b.codePointAt(j);
            if (ca != cb) {
                return Integer.compare(ca, cb);
            }
            i += Character.charCount(ca);
            j += Character.charCount(cb);
        }
        return Integer.compare(a.length() - i, b.length() - j);
    }

    static int compareContexts(List<String> a, List<String> b) {
        int min = Math.min(a.size(), b.size());
        for (int i = 0; i < min; i++) {
            int cmp = compareUnicodeScalars(a.get(i), b.get(i));
            if (cmp != 0) {
                return cmp;
            }
        }
        return Integer.compare(a.size(), b.size());
    }
}
