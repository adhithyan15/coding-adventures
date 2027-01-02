package com.codingadventures.markovchain

import java.util.ArrayDeque
import java.util.Collections
import kotlin.math.abs

/** Pure deterministic DT28 order-k Markov chain with injected-draw sampling. */
class MarkovChain(
    val order: Int,
    val smoothing: Double,
    initialStates: List<String?>? = emptyList(),
) {
    private val stateOrder = LinkedHashSet<String>()
    private val transitions = HashMap<List<String>, HashMap<String, Int>>()

    init {
        if (order < Constants.MIN_ORDER || order > Constants.MAX_ORDER) {
            throw MarkovChainException.InvalidOrderException()
        }
        if (!smoothing.isFinite() ||
            smoothing < Constants.MIN_SMOOTHING ||
            smoothing > Constants.MAX_SMOOTHING
        ) {
            throw MarkovChainException.InvalidSmoothingException()
        }
        if (initialStates == null) {
            throw MarkovChainException.UnknownStateException()
        }
        val staged = LinkedHashSet<String>()
        for (s in initialStates) {
            if (s == null) {
                throw MarkovChainException.UnknownStateException()
            }
            if (s !in staged && staged.size >= Constants.MAX_STATES) {
                throw MarkovChainException.ResourceLimitExceededException()
            }
            staged.add(s)
        }
        stateOrder.addAll(staged)
    }

    fun states(): List<String> = Collections.unmodifiableList(stateOrder.toList())

    fun train(tokens: List<String?>?) {
        if (tokens == null) {
            throw MarkovChainException.UnknownStateException()
        }
        if (tokens.size > Constants.MAX_SEQUENCE_LENGTH) {
            throw MarkovChainException.ResourceLimitExceededException()
        }
        val clean = ArrayList<String>(tokens.size)
        for (t in tokens) {
            if (t == null) {
                throw MarkovChainException.UnknownStateException()
            }
            clean.add(t)
        }
        if (clean.size < order + 1) {
            throw MarkovChainException.SeedTooShortException()
        }

        // Atomically validate MAX_STATES and MAX_CONTEXTS before mutating internal maps.
        val newStates = HashSet<String>()
        val newContexts = HashSet<List<String>>()
        for (t in clean) {
            if (t !in stateOrder && newStates.add(t)) {
                if (stateOrder.size + newStates.size > Constants.MAX_STATES) {
                    throw MarkovChainException.ResourceLimitExceededException()
                }
            }
        }
        for (i in 0..clean.size - order - 1) {
            val ctx = clean.subList(i, i + order).toList()
            if (ctx !in transitions && newContexts.add(ctx)) {
                if (transitions.size + newContexts.size > Constants.MAX_CONTEXTS) {
                    throw MarkovChainException.ResourceLimitExceededException()
                }
            }
        }

        stateOrder.addAll(clean)
        for (i in 0..clean.size - order - 1) {
            val ctx = clean.subList(i, i + order).toList()
            val next = clean[i + order]
            val bucket = transitions.getOrPut(ctx) { HashMap() }
            bucket[next] = (bucket[next] ?: 0) + 1
        }
    }

    fun trainString(text: String?) {
        if (text == null) {
            throw MarkovChainException.UnknownStateException()
        }
        train(splitCodePoints(text))
    }

    fun rowDistribution(context: List<String?>?): Map<String, Double> {
        val ctx = validateContext(context)
        val counts = transitions[ctx]
        val out = LinkedHashMap<String, Double>()

        if (counts == null) {
            if (smoothing > Constants.MIN_SMOOTHING &&
                order == Constants.MIN_ORDER &&
                stateOrder.isNotEmpty() &&
                stateOrder.containsAll(ctx)
            ) {
                val p = 1.0 / stateOrder.size
                val sortedStates = stateOrder.sortedWith(::compareUnicodeScalars)
                for (s in sortedStates) {
                    out[s] = p
                }
            }
            return Collections.unmodifiableMap(out)
        }

        var total = 0.0
        for (c in counts.values) total += c
        if (smoothing == Constants.MIN_SMOOTHING) {
            val keys = counts.keys.sortedWith(::compareUnicodeScalars)
            for (k in keys) {
                out[k] = (counts[k] ?: 0) / total
            }
            return Collections.unmodifiableMap(out)
        }

        val denom = total + smoothing * stateOrder.size
        val sortedStates = stateOrder.sortedWith(::compareUnicodeScalars)
        for (s in sortedStates) {
            val c = counts[s] ?: 0
            out[s] = (c + smoothing) / denom
        }
        return Collections.unmodifiableMap(out)
    }

    fun transitionMatrix(): Map<List<String>, Map<String, Double>> {
        val contexts = activeContexts()
        val matrix = LinkedHashMap<List<String>, Map<String, Double>>()
        for (ctx in contexts) {
            val row = rowDistribution(ctx)
            if (row.isNotEmpty()) {
                matrix[ctx] = row
            }
        }
        return Collections.unmodifiableMap(matrix)
    }

    private fun activeContexts(): List<List<String>> {
        val vertices = ArrayList<List<String>>()
        if (order == Constants.MIN_ORDER) {
            for (s in stateOrder) vertices.add(listOf(s))
        } else {
            vertices.addAll(transitions.keys)
        }
        vertices.sortWith(::compareContexts)
        return vertices
    }

    fun probability(context: List<String?>?, target: String?): Double {
        if (target == null) {
            throw MarkovChainException.UnknownStateException()
        }
        return rowDistribution(context)[target] ?: 0.0
    }

    fun nextStateWithDraw(context: List<String?>?, draw: Double): String {
        validateDraw(draw)
        val row = rowDistribution(context)
        if (row.isEmpty()) {
            throw MarkovChainException.UnknownStateException()
        }
        var cum = 0.0
        var last = ""
        for ((state, p) in row) {
            last = state
            cum += p
            if (draw < cum) {
                return state
            }
        }
        return last
    }

    fun generateWithDraws(
        seed: List<String?>?,
        targetLength: Int,
        draws: List<Double?>?,
    ): List<String> {
        if (targetLength < Constants.MIN_LENGTH) {
            throw MarkovChainException.InvalidLengthException()
        }
        if (targetLength > Constants.MAX_GENERATE_LENGTH) {
            throw MarkovChainException.ResourceLimitExceededException()
        }
        if (seed == null) {
            throw MarkovChainException.UnknownStateException()
        }
        if (seed.size > Constants.MAX_SEQUENCE_LENGTH) {
            throw MarkovChainException.ResourceLimitExceededException()
        }
        val cleanSeed = ArrayList<String>(seed.size)
        for (s in seed) {
            if (s == null) {
                throw MarkovChainException.UnknownStateException()
            }
            cleanSeed.add(s)
        }
        if (cleanSeed.size < order) {
            throw MarkovChainException.SeedTooShortException()
        }
        if (targetLength == 0) {
            return emptyList()
        }
        val initCtx = cleanSeed.subList(cleanSeed.size - order, cleanSeed.size).toList()
        if (rowDistribution(initCtx).isEmpty()) {
            throw MarkovChainException.UnknownStateException()
        }
        if (targetLength <= cleanSeed.size) {
            return Collections.unmodifiableList(cleanSeed.subList(0, targetLength).toList())
        }
        val needed = targetLength - cleanSeed.size
        if (draws == null || draws.size < needed) {
            throw MarkovChainException.InvalidDrawException()
        }
        val out = ArrayList(cleanSeed)
        for (i in 0 until needed) {
            val d = draws[i] ?: throw MarkovChainException.InvalidDrawException()
            val ctx = out.subList(out.size - order, out.size).toList()
            out.add(nextStateWithDraw(ctx, d))
        }
        return Collections.unmodifiableList(out)
    }

    fun generateStringWithDraws(
        seed: String?,
        targetLength: Int,
        draws: List<Double?>?,
    ): String {
        if (seed == null) {
            throw MarkovChainException.UnknownStateException()
        }
        val generated = generateWithDraws(splitCodePoints(seed), targetLength, draws)
        val sb = StringBuilder()
        for (tok in generated) sb.append(tok)
        return sb.toString()
    }

    fun stationaryContextDistribution(): Map<List<String>, Double> {
        val vertices = activeContexts()
        if (vertices.isEmpty()) {
            throw MarkovChainException.NotErgodicException()
        }
        val n = vertices.size
        val indexByCtx = HashMap<List<String>, Int>(n * 2)
        for (i in 0 until n) indexByCtx[vertices[i]] = i

        val matrix = Array(n) { DoubleArray(n) }
        val fwdAdj = Array(n) { ArrayList<Int>() }
        val revAdj = Array(n) { ArrayList<Int>() }

        for (u in 0 until n) {
            val ctx = vertices[u]
            val row = rowDistribution(ctx)
            if (row.isEmpty()) {
                throw MarkovChainException.NotErgodicException()
            }
            var sum = 0.0
            for ((target, p) in row) {
                sum += p
                if (p > 0.0) {
                    val nextCtx = shiftContext(ctx, target)
                    val v = indexByCtx[nextCtx] ?: throw MarkovChainException.NotErgodicException()
                    matrix[u][v] += p
                    fwdAdj[u].add(v)
                    revAdj[v].add(u)
                }
            }
            if (abs(sum - 1.0) > Constants.ROW_SUM_TOLERANCE) {
                throw MarkovChainException.NotErgodicException()
            }
        }

        val levels = bfsLevels(fwdAdj, n)
        if (levels.any { it < 0 }) {
            throw MarkovChainException.NotErgodicException()
        }
        val revLevels = bfsLevels(revAdj, n)
        if (revLevels.any { it < 0 }) {
            throw MarkovChainException.NotErgodicException()
        }

        var period = 0
        for (u in 0 until n) {
            for (v in fwdAdj[u]) {
                period = gcd(period, abs(levels[u] + 1 - levels[v]))
            }
        }
        if (period != Constants.APERIODIC_PERIOD) {
            throw MarkovChainException.NotErgodicException()
        }

        var pi = DoubleArray(n) { 1.0 / n }
        var next = DoubleArray(n)
        var converged = false
        for (iter in 0 until Constants.MAX_POWER_ITERATIONS) {
            next.fill(0.0)
            for (u in 0 until n) {
                val pu = pi[u]
                for (v in 0 until n) {
                    next[v] += pu * matrix[u][v]
                }
            }
            var maxDiff = 0.0
            for (i in 0 until n) {
                val diff = abs(next[i] - pi[i])
                if (diff > maxDiff) maxDiff = diff
            }
            val tmp = pi
            pi = next
            next = tmp
            if (maxDiff < Constants.CONVERGENCE_TOLERANCE) {
                converged = true
                break
            }
        }
        if (!converged) {
            throw MarkovChainException.NotErgodicException()
        }

        val result = LinkedHashMap<List<String>, Double>()
        for (i in 0 until n) {
            result[vertices[i]] = pi[i]
        }
        return Collections.unmodifiableMap(result)
    }

    fun stationaryDistribution(): Map<String, Double> {
        if (order != 1) {
            throw MarkovChainException.InvalidOrderException()
        }
        val ctxDist = stationaryContextDistribution()
        val result = LinkedHashMap<String, Double>()
        for ((ctx, p) in ctxDist) {
            result[ctx[0]] = p
        }
        return Collections.unmodifiableMap(result)
    }

    private fun validateContext(context: List<String?>?): List<String> {
        if (context == null) {
            throw MarkovChainException.UnknownStateException()
        }
        if (context.size < order) {
            throw MarkovChainException.SeedTooShortException()
        }
        if (context.size > order) {
            throw MarkovChainException.UnknownStateException()
        }
        val out = ArrayList<String>(order)
        for (s in context) {
            if (s == null) {
                throw MarkovChainException.UnknownStateException()
            }
            out.add(s)
        }
        return out
    }

    private companion object {
        fun validateDraw(draw: Double) {
            if (!draw.isFinite() || draw < Constants.MIN_DRAW || draw >= Constants.MAX_DRAW_EXCLUSIVE) {
                throw MarkovChainException.InvalidDrawException()
            }
        }

        fun shiftContext(ctx: List<String>, nextState: String): List<String> {
            val shifted = ArrayList<String>(ctx.size)
            for (i in 1 until ctx.size) shifted.add(ctx[i])
            shifted.add(nextState)
            return shifted
        }

        fun bfsLevels(adj: Array<ArrayList<Int>>, n: Int): IntArray {
            val dist = IntArray(n) { -1 }
            val q = ArrayDeque<Int>()
            dist[0] = 0
            q.add(0)
            while (q.isNotEmpty()) {
                val u = q.poll()
                for (v in adj[u]) {
                    if (dist[v] < 0) {
                        dist[v] = dist[u] + 1
                        q.add(v)
                    }
                }
            }
            return dist
        }

        fun gcd(a: Int, b: Int): Int {
            var x = abs(a)
            var y = abs(b)
            while (y != 0) {
                val t = x % y
                x = y
                y = t
            }
            return x
        }

        fun splitCodePoints(text: String): List<String> {
            val out = ArrayList<String>()
            var i = 0
            val n = text.length
            while (i < n) {
                val cp = text.codePointAt(i)
                out.add(Character.toString(cp))
                i += Character.charCount(cp)
            }
            return out
        }

        fun compareUnicodeScalars(a: String, b: String): Int {
            var i = 0
            var j = 0
            while (i < a.length && j < b.length) {
                val ca = a.codePointAt(i)
                val cb = b.codePointAt(j)
                if (ca != cb) return ca.compareTo(cb)
                i += Character.charCount(ca)
                j += Character.charCount(cb)
            }
            return (a.length - i).compareTo(b.length - j)
        }

        fun compareContexts(a: List<String>, b: List<String>): Int {
            val min = minOf(a.size, b.size)
            for (i in 0 until min) {
                val cmp = compareUnicodeScalars(a[i], b[i])
                if (cmp != 0) return cmp
            }
            return a.size.compareTo(b.size)
        }
    }
}
