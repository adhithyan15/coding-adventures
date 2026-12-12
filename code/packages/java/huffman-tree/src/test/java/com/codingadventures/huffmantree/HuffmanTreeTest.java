package com.codingadventures.huffmantree;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Comprehensive tests for {@link HuffmanTree}.
 */
public final class HuffmanTreeTest {

    private HuffmanTreeTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "buildEmptyThrows", HuffmanTreeTest::buildEmptyThrows);
        test(suite, "buildNullThrows", HuffmanTreeTest::buildNullThrows);
        test(suite, "buildZeroFreqThrows", HuffmanTreeTest::buildZeroFreqThrows);
        test(suite, "buildNegativeFreqThrows", HuffmanTreeTest::buildNegativeFreqThrows);
        test(suite, "singleSymbol", HuffmanTreeTest::singleSymbol);
        test(suite, "twoSymbols", HuffmanTreeTest::twoSymbols);
        test(suite, "threeSymbols", HuffmanTreeTest::threeSymbols);
        test(suite, "isValidAfterBuild", HuffmanTreeTest::isValidAfterBuild);
        test(suite, "largeAlphabet", HuffmanTreeTest::largeAlphabet);
        test(suite, "codeTableAAABBCFrequencies", HuffmanTreeTest::codeTableAAABBCFrequencies);
        test(suite, "codeTableSingleSymbol", HuffmanTreeTest::codeTableSingleSymbol);
        test(suite, "codeTablePrefixFree", HuffmanTreeTest::codeTablePrefixFree);
        test(suite, "codeTableContainsAllSymbols", HuffmanTreeTest::codeTableContainsAllSymbols);
        test(suite, "codeForMatchesTable", HuffmanTreeTest::codeForMatchesTable);
        test(suite, "codeForMissing", HuffmanTreeTest::codeForMissing);
        test(suite, "codeForSingleSymbol", HuffmanTreeTest::codeForSingleSymbol);
        test(suite, "canonicalAAABBC", HuffmanTreeTest::canonicalAAABBC);
        test(suite, "canonicalLengthsMatchRegular", HuffmanTreeTest::canonicalLengthsMatchRegular);
        test(suite, "canonicalSingleSymbol", HuffmanTreeTest::canonicalSingleSymbol);
        test(suite, "canonicalPrefixFree", HuffmanTreeTest::canonicalPrefixFree);
        test(suite, "roundTripSingleSymbol", HuffmanTreeTest::roundTripSingleSymbol);
        test(suite, "roundTripAAABBC", HuffmanTreeTest::roundTripAAABBC);
        test(suite, "roundTripAllBytes", HuffmanTreeTest::roundTripAllBytes);
        test(suite, "decodeExhausted", HuffmanTreeTest::decodeExhausted);
        test(suite, "weightSum", HuffmanTreeTest::weightSum);
        test(suite, "depthSingleSymbol", HuffmanTreeTest::depthSingleSymbol);
        test(suite, "depthTwoSymbols", HuffmanTreeTest::depthTwoSymbols);
        test(suite, "depthThreeSymbols", HuffmanTreeTest::depthThreeSymbols);
        test(suite, "symbolCountBasic", HuffmanTreeTest::symbolCountBasic);
        test(suite, "leavesWithCodesSingle", HuffmanTreeTest::leavesWithCodesSingle);
        test(suite, "leavesWithCodesThreeSymbols", HuffmanTreeTest::leavesWithCodesThreeSymbols);
        test(suite, "equalWeightsValid", HuffmanTreeTest::equalWeightsValid);
        test(suite, "equalWeightsDeterministic", HuffmanTreeTest::equalWeightsDeterministic);
        test(suite, "equalWeightsLowerSymbolLeft", HuffmanTreeTest::equalWeightsLowerSymbolLeft);
        test(suite, "isValidTrue", HuffmanTreeTest::isValidTrue);
        test(suite, "isValidLarge", HuffmanTreeTest::isValidLarge);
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

    /** Convenience: build from int pairs (symbol, freq). */
    private static HuffmanTree build(int... pairs) {
        List<int[]> weights = new ArrayList<>();
        for (int i = 0; i < pairs.length; i += 2) {
            weights.add(new int[]{pairs[i], pairs[i + 1]});
        }
        return HuffmanTree.build(weights);
    }

    private static void buildEmptyThrows() {
        expectThrown(() -> HuffmanTree.build(List.of())).toThrow(IllegalArgumentException.class);
    }

    private static void buildNullThrows() {
        expectThrown(() -> HuffmanTree.build(null)).toThrow(IllegalArgumentException.class);
    }

    private static void buildZeroFreqThrows() {
        expectThrown(() -> build(65, 0)).toThrow(IllegalArgumentException.class);
    }

    private static void buildNegativeFreqThrows() {
        expectThrown(() -> build(65, -1)).toThrow(IllegalArgumentException.class);
    }

    private static void singleSymbol() {
        HuffmanTree tree = build(65, 5);
        expect(tree.symbolCount()).toBe(1);
        expect(tree.weight()).toBe(5);
    }

    private static void twoSymbols() {
        HuffmanTree tree = build(65, 3, 66, 1);
        expect(tree.symbolCount()).toBe(2);
        expect(tree.weight()).toBe(4);
    }

    private static void threeSymbols() {
        HuffmanTree tree = build(65, 3, 66, 2, 67, 1);
        expect(tree.symbolCount()).toBe(3);
        expect(tree.weight()).toBe(6);
    }

    private static void isValidAfterBuild() {
        HuffmanTree tree = build(65, 3, 66, 2, 67, 1);
        expect(tree.isValid()).toBeTrue();
    }

    private static void largeAlphabet() {
        List<int[]> weights = new ArrayList<>();
        for (int i = 0; i < 256; i++) weights.add(new int[]{i, i + 1});
        HuffmanTree tree = HuffmanTree.build(weights);
        expect(tree.symbolCount()).toBe(256);
        expect(tree.isValid()).toBeTrue();
    }

    private static void codeTableAAABBCFrequencies() {
        HuffmanTree tree = build(65, 3, 66, 2, 67, 1);
        Map<Integer, String> table = tree.codeTable();
        expect(table.get(65).length()).toBeLessThan(table.get(66).length());
        expect(table.get(66).length()).toBeLessThanOrEqual(table.get(67).length());
    }

    private static void codeTableSingleSymbol() {
        HuffmanTree tree = build(65, 1);
        expect(tree.codeTable().get(65)).toBe("0");
    }

    private static void codeTablePrefixFree() {
        List<int[]> weights = new ArrayList<>();
        for (int i = 0; i < 10; i++) weights.add(new int[]{i, i + 1});
        HuffmanTree tree = HuffmanTree.build(weights);
        Map<Integer, String> table = tree.codeTable();
        List<String> codes = new ArrayList<>(table.values());
        for (int i = 0; i < codes.size(); i++) {
            for (int j = 0; j < codes.size(); j++) {
                if (i != j && codes.get(i).startsWith(codes.get(j))) {
                    throw new BootstrapAssertionError(codes.get(i) + " starts with " + codes.get(j));
                }
            }
        }
    }

    private static void codeTableContainsAllSymbols() {
        HuffmanTree tree = build(65, 3, 66, 2, 67, 1);
        Map<Integer, String> table = tree.codeTable();
        expect(table.containsKey(65)).toBeTrue();
        expect(table.containsKey(66)).toBeTrue();
        expect(table.containsKey(67)).toBeTrue();
    }

    private static void codeForMatchesTable() {
        HuffmanTree tree = build(65, 3, 66, 2, 67, 1);
        Map<Integer, String> table = tree.codeTable();
        expect(tree.codeFor(65)).toBe(table.get(65));
        expect(tree.codeFor(66)).toBe(table.get(66));
        expect(tree.codeFor(67)).toBe(table.get(67));
    }

    private static void codeForMissing() {
        HuffmanTree tree = build(65, 3, 66, 2);
        expect(tree.codeFor(99)).toBeNull();
    }

    private static void codeForSingleSymbol() {
        HuffmanTree tree = build(65, 5);
        expect(tree.codeFor(65)).toBe("0");
    }

    private static void canonicalAAABBC() {
        HuffmanTree tree = build(65, 3, 66, 2, 67, 1);
        Map<Integer, String> canonical = tree.canonicalCodeTable();
        expect(canonical.get(65)).toBe("0");
        expect(canonical.get(66)).toBe("10");
        expect(canonical.get(67)).toBe("11");
    }

    private static void canonicalLengthsMatchRegular() {
        List<int[]> weights = new ArrayList<>();
        for (int i = 0; i < 8; i++) weights.add(new int[]{i, i + 1});
        HuffmanTree tree = HuffmanTree.build(weights);
        Map<Integer, String> regular = tree.codeTable();
        Map<Integer, String> canonical = tree.canonicalCodeTable();
        for (int sym : regular.keySet()) {
            if (regular.get(sym).length() != canonical.get(sym).length()) {
                throw new BootstrapAssertionError(
                        "Length mismatch for symbol " + sym
                                + ": expected " + regular.get(sym).length()
                                + ", got " + canonical.get(sym).length());
            }
        }
    }

    private static void canonicalSingleSymbol() {
        HuffmanTree tree = build(65, 5);
        expect(tree.canonicalCodeTable().get(65)).toBe("0");
    }

    private static void canonicalPrefixFree() {
        List<int[]> weights = new ArrayList<>();
        for (int i = 0; i < 10; i++) weights.add(new int[]{i, i + 1});
        HuffmanTree tree = HuffmanTree.build(weights);
        Map<Integer, String> canonical = tree.canonicalCodeTable();
        List<String> codes = new ArrayList<>(canonical.values());
        for (int i = 0; i < codes.size(); i++) {
            for (int j = 0; j < codes.size(); j++) {
                if (i != j) {
                    expect(codes.get(i).startsWith(codes.get(j))).toBeFalse();
                }
            }
        }
    }

    private static void roundTripSingleSymbol() {
        HuffmanTree tree = build(65, 5);
        Map<Integer, String> table = tree.codeTable();
        String bits = table.get(65) + table.get(65) + table.get(65);
        expect(tree.decodeAll(bits, 3)).toEqual(List.of(65, 65, 65));
    }

    private static void roundTripAAABBC() {
        List<Integer> symbols = List.of(65, 65, 65, 66, 66, 67);
        HuffmanTree tree = build(65, 3, 66, 2, 67, 1);
        Map<Integer, String> table = tree.codeTable();
        StringBuilder sb = new StringBuilder();
        for (int s : symbols) sb.append(table.get(s));
        expect(tree.decodeAll(sb.toString(), symbols.size())).toEqual(symbols);
    }

    private static void roundTripAllBytes() {
        List<int[]> weights = new ArrayList<>();
        for (int i = 0; i < 256; i++) weights.add(new int[]{i, i + 1});
        HuffmanTree tree = HuffmanTree.build(weights);
        Map<Integer, String> table = tree.codeTable();
        StringBuilder sb = new StringBuilder();
        List<Integer> symbols = new ArrayList<>();
        for (int i = 0; i < 256; i++) {
            symbols.add(i);
            sb.append(table.get(i));
        }
        expect(tree.decodeAll(sb.toString(), 256)).toEqual(symbols);
    }

    private static void decodeExhausted() {
        HuffmanTree tree = build(65, 3, 66, 2, 67, 1);
        expectThrown(() -> tree.decodeAll("0", 5)).toThrow(IllegalArgumentException.class);
    }

    private static void weightSum() {
        HuffmanTree tree = build(65, 3, 66, 2, 67, 1);
        expect(tree.weight()).toBe(6);
    }

    private static void depthSingleSymbol() {
        expect(build(65, 1).depth()).toBe(0);
    }

    private static void depthTwoSymbols() {
        expect(build(65, 3, 66, 1).depth()).toBe(1);
    }

    private static void depthThreeSymbols() {
        expect(build(65, 3, 66, 2, 67, 1).depth()).toBe(2);
    }

    private static void symbolCountBasic() {
        List<int[]> weights = new ArrayList<>();
        for (int i = 0; i < 10; i++) weights.add(new int[]{i, i + 1});
        expect(HuffmanTree.build(weights).symbolCount()).toBe(10);
    }

    private static void leavesWithCodesSingle() {
        HuffmanTree tree = build(65, 5);
        List<Object[]> leaves = tree.leavesWithCodes();
        expect(leaves.size()).toBe(1);
        expect((int) leaves.get(0)[0]).toBe(65);
        expect((String) leaves.get(0)[1]).toBe("0");
    }

    private static void leavesWithCodesThreeSymbols() {
        HuffmanTree tree = build(65, 3, 66, 2, 67, 1);
        List<Object[]> leaves = tree.leavesWithCodes();
        expect(leaves.size()).toBe(3);
        Set<Integer> syms = new HashSet<>();
        for (Object[] leaf : leaves) syms.add((Integer) leaf[0]);
        expect(syms.contains(65)).toBeTrue();
        expect(syms.contains(66)).toBeTrue();
        expect(syms.contains(67)).toBeTrue();
    }

    private static void equalWeightsValid() {
        HuffmanTree tree = build(65, 1, 66, 1, 67, 1, 68, 1);
        expect(tree.isValid()).toBeTrue();
        expect(tree.symbolCount()).toBe(4);
        expect(tree.weight()).toBe(4);
    }

    private static void equalWeightsDeterministic() {
        List<int[]> weights = new ArrayList<>();
        for (int i = 0; i < 8; i++) weights.add(new int[]{i, 1});
        HuffmanTree t1 = HuffmanTree.build(new ArrayList<>(weights));
        HuffmanTree t2 = HuffmanTree.build(new ArrayList<>(weights));
        expect(t1.codeTable()).toEqual(t2.codeTable());
    }

    private static void equalWeightsLowerSymbolLeft() {
        HuffmanTree tree = build(65, 1, 66, 1);
        Map<Integer, String> table = tree.codeTable();
        expect(table.get(65).length()).toBe(1);
        expect(table.get(66).length()).toBe(1);
    }

    private static void isValidTrue() {
        expect(build(65, 3, 66, 2, 67, 1).isValid()).toBeTrue();
    }

    private static void isValidLarge() {
        List<int[]> weights = new ArrayList<>();
        for (int i = 0; i < 50; i++) weights.add(new int[]{i, i + 1});
        expect(HuffmanTree.build(weights).isValid()).toBeTrue();
    }
}
