package com.codingadventures.huffmantree

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = HuffmanTreeTest()

    add(suite, "construction/buildEmptyThrows", t::buildEmptyThrows)
    add(suite, "construction/buildZeroFreqThrows", t::buildZeroFreqThrows)
    add(suite, "construction/buildNegativeFreqThrows", t::buildNegativeFreqThrows)
    add(suite, "construction/singleSymbol", t::singleSymbol)
    add(suite, "construction/twoSymbols", t::twoSymbols)
    add(suite, "construction/threeSymbols", t::threeSymbols)
    add(suite, "construction/isValidAfterBuild", t::isValidAfterBuild)
    add(suite, "construction/largeAlphabet", t::largeAlphabet)

    add(suite, "codeTable/aaabbcFrequencies", t::codeTableAAABBCFrequencies)
    add(suite, "codeTable/singleSymbol", t::codeTableSingleSymbol)
    add(suite, "codeTable/prefixFree", t::codeTablePrefixFree)
    add(suite, "codeTable/containsAllSymbols", t::codeTableContainsAllSymbols)

    add(suite, "codeFor/matchesTable", t::codeForMatchesTable)
    add(suite, "codeFor/missing", t::codeForMissing)
    add(suite, "codeFor/singleSymbol", t::codeForSingleSymbol)

    add(suite, "canonical/aaabbc", t::canonicalAAABBC)
    add(suite, "canonical/lengthsMatchRegular", t::canonicalLengthsMatchRegular)
    add(suite, "canonical/singleSymbol", t::canonicalSingleSymbol)
    add(suite, "canonical/prefixFree", t::canonicalPrefixFree)

    add(suite, "roundTrip/singleSymbol", t::roundTripSingleSymbol)
    add(suite, "roundTrip/aaabbc", t::roundTripAAABBC)
    add(suite, "roundTrip/allBytes", t::roundTripAllBytes)
    add(suite, "roundTrip/decodeExhausted", t::decodeExhausted)

    add(suite, "inspection/weightSum", t::weightSum)
    add(suite, "inspection/depthSingleSymbol", t::depthSingleSymbol)
    add(suite, "inspection/depthTwoSymbols", t::depthTwoSymbols)
    add(suite, "inspection/depthThreeSymbols", t::depthThreeSymbols)
    add(suite, "inspection/symbolCountBasic", t::symbolCountBasic)
    add(suite, "inspection/leavesWithCodesSingle", t::leavesWithCodesSingle)
    add(suite, "inspection/leavesWithCodesThreeSymbols", t::leavesWithCodesThreeSymbols)

    add(suite, "determinism/equalWeightsValid", t::equalWeightsValid)
    add(suite, "determinism/equalWeightsDeterministic", t::equalWeightsDeterministic)
    add(suite, "determinism/equalWeightsLowerSymbolLeft", t::equalWeightsLowerSymbolLeft)

    add(suite, "isValid/true", t::isValidTrue)
    add(suite, "isValid/large", t::isValidLarge)

    exitProcess(L0Runner.runMain(suite, args))
}

private fun add(suite: Suite, id: String, body: () -> Unit) {
    suite.add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

/**
 * Comprehensive tests for [HuffmanTree].
 *
 * Test organisation:
 * 1. Construction — empty/zero-freq errors, single, two, three symbols
 * 2. Code table — prefix-free property, single-symbol convention
 * 3. codeFor — hit, miss, single-symbol
 * 4. Canonical code table — AAABBC example, same lengths as regular, prefix-free
 * 5. Encode/decode round-trips — single, three symbols, all 256 bytes
 * 6. decodeAll error — exhausted bit stream
 * 7. Inspection — weight, depth, symbolCount, leavesWithCodes
 * 8. Tie-breaking determinism
 * 9. isValid
 */
class HuffmanTreeTest {

    // =========================================================================
    // Helpers
    // =========================================================================

    private fun build(vararg pairs: Int): HuffmanTree {
        val weights = (pairs.indices step 2).map { i ->
            intArrayOf(pairs[i], pairs[i + 1])
        }
        return HuffmanTree.build(weights)
    }

    // =========================================================================
    // 1. Construction
    // =========================================================================

    fun buildEmptyThrows() {
        expectThrown { HuffmanTree.build(emptyList()) }.toThrow<IllegalArgumentException>()
    }

    fun buildZeroFreqThrows() {
        expectThrown { build(65, 0) }.toThrow<IllegalArgumentException>()
    }

    fun buildNegativeFreqThrows() {
        expectThrown { build(65, -1) }.toThrow<IllegalArgumentException>()
    }

    fun singleSymbol() {
        val tree = build(65, 5)
        expect(tree.symbolCount()).toBe(1)
        expect(tree.weight()).toBe(5)
    }

    fun twoSymbols() {
        val tree = build(65, 3, 66, 1)
        expect(tree.symbolCount()).toBe(2)
        expect(tree.weight()).toBe(4)
    }

    fun threeSymbols() {
        val tree = build(65, 3, 66, 2, 67, 1)
        expect(tree.symbolCount()).toBe(3)
        expect(tree.weight()).toBe(6)
    }

    fun isValidAfterBuild() {
        expect(build(65, 3, 66, 2, 67, 1).isValid()).toBeTrue()
    }

    fun largeAlphabet() {
        val weights = (0 until 256).map { i -> intArrayOf(i, i + 1) }
        val tree = HuffmanTree.build(weights)
        expect(tree.symbolCount()).toBe(256)
        expect(tree.isValid()).toBeTrue()
    }

    // =========================================================================
    // 2. Code table
    // =========================================================================

    fun codeTableAAABBCFrequencies() {
        val tree = build(65, 3, 66, 2, 67, 1)
        val table = tree.codeTable()
        expect(table.getValue(65).length < table.getValue(66).length).toBeTrue()
        expect(table.getValue(66).length <= table.getValue(67).length).toBeTrue()
    }

    fun codeTableSingleSymbol() {
        expect(build(65, 1).codeTable()[65]).toBe("0")
    }

    fun codeTablePrefixFree() {
        val weights = (0 until 10).map { i -> intArrayOf(i, i + 1) }
        val table = HuffmanTree.build(weights).codeTable()
        val codes = table.values.toList()
        for (i in codes.indices) {
            for (j in codes.indices) {
                if (i != j) {
                    expect(codes[i].startsWith(codes[j])).toBeFalse()
                }
            }
        }
    }

    fun codeTableContainsAllSymbols() {
        val table = build(65, 3, 66, 2, 67, 1).codeTable()
        expect(table.containsKey(65)).toBeTrue()
        expect(table.containsKey(66)).toBeTrue()
        expect(table.containsKey(67)).toBeTrue()
    }

    // =========================================================================
    // 3. codeFor
    // =========================================================================

    fun codeForMatchesTable() {
        val tree = build(65, 3, 66, 2, 67, 1)
        val table = tree.codeTable()
        expect(tree.codeFor(65)).toBe(table[65])
        expect(tree.codeFor(66)).toBe(table[66])
        expect(tree.codeFor(67)).toBe(table[67])
    }

    fun codeForMissing() {
        expect(build(65, 3, 66, 2).codeFor(99)).toBeNull()
    }

    fun codeForSingleSymbol() {
        expect(build(65, 5).codeFor(65)).toBe("0")
    }

    // =========================================================================
    // 4. Canonical code table
    // =========================================================================

    fun canonicalAAABBC() {
        val canonical = build(65, 3, 66, 2, 67, 1).canonicalCodeTable()
        expect(canonical[65]).toBe("0")
        expect(canonical[66]).toBe("10")
        expect(canonical[67]).toBe("11")
    }

    fun canonicalLengthsMatchRegular() {
        val weights = (0 until 8).map { i -> intArrayOf(i, i + 1) }
        val tree = HuffmanTree.build(weights)
        val regular = tree.codeTable()
        val canonical = tree.canonicalCodeTable()
        for (sym in regular.keys) {
            expect(canonical.getValue(sym).length).toBe(regular.getValue(sym).length)
        }
    }

    fun canonicalSingleSymbol() {
        expect(build(65, 5).canonicalCodeTable()[65]).toBe("0")
    }

    fun canonicalPrefixFree() {
        val weights = (0 until 10).map { i -> intArrayOf(i, i + 1) }
        val canonical = HuffmanTree.build(weights).canonicalCodeTable()
        val codes = canonical.values.toList()
        for (i in codes.indices) {
            for (j in codes.indices) {
                if (i != j) {
                    expect(codes[i].startsWith(codes[j])).toBeFalse()
                }
            }
        }
    }

    // =========================================================================
    // 5. Encode / decode round-trips
    // =========================================================================

    fun roundTripSingleSymbol() {
        val tree = build(65, 5)
        val code = tree.codeTable().getValue(65)
        val bits = code + code + code
        expect(tree.decodeAll(bits, 3)).toBe(listOf(65, 65, 65))
    }

    fun roundTripAAABBC() {
        val symbols = listOf(65, 65, 65, 66, 66, 67)
        val tree = build(65, 3, 66, 2, 67, 1)
        val table = tree.codeTable()
        val bits = symbols.joinToString("") { table.getValue(it) }
        expect(tree.decodeAll(bits, symbols.size)).toBe(symbols)
    }

    fun roundTripAllBytes() {
        val weights = (0 until 256).map { i -> intArrayOf(i, i + 1) }
        val tree = HuffmanTree.build(weights)
        val table = tree.codeTable()
        val symbols = (0 until 256).toList()
        val bits = symbols.joinToString("") { table.getValue(it) }
        expect(tree.decodeAll(bits, 256)).toBe(symbols)
    }

    fun decodeExhausted() {
        val tree = build(65, 3, 66, 2, 67, 1)
        expectThrown { tree.decodeAll("0", 5) }.toThrow<IllegalArgumentException>()
    }

    // =========================================================================
    // 6. Inspection
    // =========================================================================

    fun weightSum() {
        expect(build(65, 3, 66, 2, 67, 1).weight()).toBe(6)
    }

    fun depthSingleSymbol() {
        expect(build(65, 1).depth()).toBe(0)
    }

    fun depthTwoSymbols() {
        expect(build(65, 3, 66, 1).depth()).toBe(1)
    }

    fun depthThreeSymbols() {
        expect(build(65, 3, 66, 2, 67, 1).depth()).toBe(2)
    }

    fun symbolCountBasic() {
        val weights = (0 until 10).map { i -> intArrayOf(i, i + 1) }
        expect(HuffmanTree.build(weights).symbolCount()).toBe(10)
    }

    fun leavesWithCodesSingle() {
        val leaves = build(65, 5).leavesWithCodes()
        expect(leaves.size).toBe(1)
        expect(leaves[0].first).toBe(65)
        expect(leaves[0].second).toBe("0")
    }

    fun leavesWithCodesThreeSymbols() {
        val tree = build(65, 3, 66, 2, 67, 1)
        val leaves = tree.leavesWithCodes()
        expect(leaves.size).toBe(3)
        val syms = leaves.map { it.first }.toSet()
        expect(65 in syms).toBeTrue()
        expect(66 in syms).toBeTrue()
        expect(67 in syms).toBeTrue()
    }

    // =========================================================================
    // 7. Tie-breaking determinism
    // =========================================================================

    fun equalWeightsValid() {
        val tree = build(65, 1, 66, 1, 67, 1, 68, 1)
        expect(tree.isValid()).toBeTrue()
        expect(tree.symbolCount()).toBe(4)
        expect(tree.weight()).toBe(4)
    }

    fun equalWeightsDeterministic() {
        val weights = (0 until 8).map { i -> intArrayOf(i, 1) }
        val t1 = HuffmanTree.build(weights.map { it.clone() })
        val t2 = HuffmanTree.build(weights.map { it.clone() })
        expect(t2.codeTable()).toBe(t1.codeTable())
    }

    fun equalWeightsLowerSymbolLeft() {
        val table = build(65, 1, 66, 1).codeTable()
        expect(table.getValue(65).length).toBe(1)
        expect(table.getValue(66).length).toBe(1)
    }

    // =========================================================================
    // 8. isValid
    // =========================================================================

    fun isValidTrue() {
        expect(build(65, 3, 66, 2, 67, 1).isValid()).toBeTrue()
    }

    fun isValidLarge() {
        val weights = (0 until 50).map { i -> intArrayOf(i, i + 1) }
        expect(HuffmanTree.build(weights).isValid()).toBeTrue()
    }
}
