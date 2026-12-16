package com.codingadventures.kotlin.microbenchmark

import com.codingadventures.jsonvalue.JsonArray
import com.codingadventures.jsonvalue.JsonNull
import com.codingadventures.jsonvalue.JsonNumber
import com.codingadventures.jsonvalue.JsonObject
import com.codingadventures.jsonvalue.JsonString
import com.codingadventures.jsonvalue.JsonValue
import com.codingadventures.jsonvalue.JsonValueError
import com.codingadventures.jsonvalue.JsonValues
import java.io.InputStream
import java.nio.ByteBuffer
import java.nio.CharBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.Path
import java.util.ArrayDeque

/** JSON report codec that accepts only exact signed 64-bit integral tokens. */
object ReportCodec {
    private const val maximumJsonBytes = 4 * 1024 * 1024
    private const val maximumJsonNodes = 65_536
    // Valid JSON needs at most five tokens per value; see rejectTooManyValues.
    private const val maximumJsonTokens = 5L * maximumJsonNodes + 8
    // json-value refuses number literals longer than this.
    private const val maximumNumberLength = 4_300
    private val topKeys = setOf("workload", "invocation", "revision", "runtime", "os", "arch", "config", "batch_size", "pairs", "analysis")
    private val configKeys = setOf("pairs", "confidence_percent", "minimum_factor", "seed", "target_ns", "max_batch")

    fun toJson(report: Report, invocation: List<String>, revision: String, runtime: String, os: String, arch: String): String {
        val root = linkedMapOf<String, Any?>(
            "workload" to "indexed-array-sum-4096", "invocation" to invocation,
            "revision" to revision, "runtime" to runtime, "os" to os, "arch" to arch,
            "config" to linkedMapOf("pairs" to report.config.pairs, "confidence_percent" to report.config.confidencePercent,
                "minimum_factor" to report.config.minimumFactor, "seed" to report.config.seed,
                "target_ns" to report.config.targetNs, "max_batch" to report.config.maxBatch),
            "batch_size" to report.batchSize,
            "pairs" to report.pairs.map { linkedMapOf("baseline_ns" to it.baselineNs, "candidate_ns" to it.candidateNs, "order" to it.order) },
            "analysis" to linkedMapOf("ratio" to report.analysis.ratio,
                "interval" to if (report.analysis.hasInterval) listOf(report.analysis.low, report.analysis.high) else null,
                "verdict" to report.analysis.verdict),
        )
        return StringBuilder().also { write(root, 0, it) }.append('\n').toString()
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
    // Int, Long, Double and null.
    private fun write(value: Any?, level: Int, out: StringBuilder) {
        when (value) {
            null -> out.append("null")
            is String -> writeString(value, out)
            is Double -> if (value.isFinite()) out.append(value) else writeString(value.toString(), out)
            is Map<*, *> -> {
                out.append('{')
                var separator = "\n"
                for ((key, member) in value) {
                    out.append(separator).append("  ".repeat(level + 1))
                    writeString(key as String, out)
                    out.append(" : ")
                    write(member, level + 1, out)
                    separator = ",\n"
                }
                out.append('\n').append("  ".repeat(level)).append('}')
            }
            is List<*> -> {
                if (value.isEmpty()) {
                    out.append("[ ]")
                } else {
                    out.append("[ ")
                    value.forEachIndexed { index, element ->
                        if (index > 0) out.append(", ")
                        write(element, level, out)
                    }
                    out.append(" ]")
                }
            }
            else -> out.append(value) // Int and Long: plain digits
        }
    }

    private fun writeString(text: String, out: StringBuilder) {
        out.append('"')
        for (character in text) {
            when (character) {
                '"' -> out.append("\\\"")
                '\\' -> out.append("\\\\")
                '\b' -> out.append("\\b")
                '\u000C' -> out.append("\\f")
                '\n' -> out.append("\\n")
                '\r' -> out.append("\\r")
                '\t' -> out.append("\\t")
                else -> if (character < ' ') out.append("\\u%04X".format(character.code)) else out.append(character)
            }
        }
        out.append('"')
    }

    fun replay(text: String): Report {
        checkTextSize(text)
        val root = parse(text)
        require(root is JsonObject) { "report must be an object" }
        validateNodeBudget(root)
        val fields = names(root)
        require(fields == topKeys || fields == topKeys + "profile") { "report fields do not match portable schema" }
        val workload = metadataString(root, "workload")
        require(isValidWorkload(workload)) { "workload must contain a non-ASCII-whitespace character and no NUL" }
        val invocation = (root.get("invocation") as? JsonArray)?.elements()
        require(invocation != null && invocation.all { it is JsonString }) { "invocation must contain strings" }
        require(invocation.all { '\u0000' !in (it as JsonString).value() }) { "invocation entries must not contain NUL" }
        listOf("revision", "runtime", "os", "arch").forEach { metadataString(root, it) }
        if ("profile" in fields) metadataString(root, "profile")
        val cfg = root.get("config")
        require(cfg is JsonObject && names(cfg) == configKeys) { "invalid config fields" }
        val config = Config(
            int(cfg, "pairs", 1, 10_000), int(cfg, "confidence_percent", 1, 99), number(cfg, "minimum_factor"),
            long(cfg, "seed", Long.MIN_VALUE, Long.MAX_VALUE), long(cfg, "target_ns", 1, Long.MAX_VALUE),
            long(cfg, "max_batch", 1, Long.MAX_VALUE),
        )
        config.validate()
        val batchSize = long(root, "batch_size", 1, config.maxBatch)
        val rows = (root.get("pairs") as? JsonArray)?.elements()
        require(rows != null && rows.size == config.pairs) { "pair count does not match config" }
        val pairs = rows.map { row ->
            require(row is JsonObject && names(row) == setOf("baseline_ns", "candidate_ns", "order")) { "invalid pair fields" }
            Observation(long(row, "baseline_ns", 1, Long.MAX_VALUE), long(row, "candidate_ns", 1, Long.MAX_VALUE), string(row, "order"))
        }
        require(pairs.count { it.order == Microbenchmark.BASELINE_FIRST } == (config.pairs + 1) / 2) { "pair order schedule is unbalanced" }
        val analysis = Microbenchmark.analyze(pairs, config.confidencePercent, config.minimumFactor)
        checkAnalysis(root.get("analysis"), analysis)
        return Report(config, batchSize, pairs, analysis)
    }

    // ---- Reading -----------------------------------------------------------------
    //
    // The reader is json-value (RFC 8259, depth capped at JsonValues.MAX_DEPTH = 128, number
    // literals capped at 4,300 characters, one document and nothing after it), plus a
    // duplicate-key check, because json-value keeps the last of two equal keys silently and a
    // report that says "seed" twice is ambiguous rather than merely redundant.

    private fun parse(text: String): JsonValue {
        // Count values before building anything: json-value's grammar parser spends far more memory per
        // value (tokens, AST, memo table) than the node budget below allows for, so a 4 MB run of "1,"
        // must be refused here, not after it has exhausted the heap.
        rejectTooManyValues(text)
        val root = try {
            JsonValues.parse(text)
        } catch (error: JsonValueError) {
            throw IllegalArgumentException("invalid JSON report", error)
        }
        rejectDuplicateKeys(text)
        return root
    }

    /**
     * Counts the values in the text in one pass, without parsing, and throws past the node budget.
     * Outside strings, every value is the root, the member after a ':', an element after a ',' inside
     * an array, or the first element right after a '['. The count is exact for valid JSON and, because
     * only valid JSON gets past the parser, never lower than the number of nodes validateNodeBudget
     * would see. Strings are skipped by hand (a backslash hides the next character).
     *
     * Counting values alone is not enough: text that is not valid JSON, such as four million commas
     * or "1 1 1 ...", holds almost no values by this count, yet json-value's lexer would still build
     * a token for every piece before the parser rejected it. So the same pass also counts tokens
     * (each string, each structural character, each run of other non-space characters) and refuses
     * more than [maximumJsonTokens]. Valid JSON needs at most five tokens per value (key, ':', both
     * brackets of an empty container, ','), so that bound never refuses a report the value budget would accept.
     *
     * The token count assumes each run of other characters is one lexer token, which holds only for a
     * JSON literal: the lexer would split "truetrue..." or "1-1-..." into millions of tokens. So every
     * run is checked against the literal grammar as soon as it ends ([requireJsonLiteral]); anything
     * else is not valid JSON and is refused here, before json-value sees it.
     */
    private fun rejectTooManyValues(text: String) {
        val open = StringBuilder() // one char per open container: '[' or '{'
        var values = 1L
        var tokens = 0L
        var bareStart = -1 // where the current run of non-space, non-structural characters began, or -1
        var firstElement = false // the previous significant character was '['
        var index = 0
        while (index < text.length) {
            val character = text[index]
            val structural = character == '"' || character == '[' || character == ']' || character == '{' ||
                character == '}' || character == ',' || character == ':'
            val whitespace = character == ' ' || character == '\t' || character == '\n' || character == '\r'
            if (structural || whitespace) {
                if (bareStart >= 0) requireJsonLiteral(text, bareStart, index)
                bareStart = -1
                if (whitespace) { index++; continue }
                tokens++
            } else if (bareStart < 0) {
                bareStart = index
                tokens++
            }
            if (firstElement && character != ']') values++
            firstElement = character == '['
            when (character) {
                '"' -> {
                    index++
                    while (index < text.length && text[index] != '"') index += if (text[index] == '\\') 2 else 1
                }
                '[', '{' -> open.append(character)
                ']', '}' -> if (open.isNotEmpty()) open.setLength(open.length - 1)
                ':' -> values++
                ',' -> if (open.isNotEmpty() && open[open.length - 1] == '[') values++
            }
            require(values <= maximumJsonNodes && tokens <= maximumJsonTokens) { "report exceeds the JSON value limit" }
            index++
        }
        if (bareStart >= 0) requireJsonLiteral(text, bareStart, text.length)
    }

    /**
     * Throws unless text[start, end) is one JSON literal: true, false, null, or a number
     * -?(0|[1-9][0-9]*)(.[0-9]+)?([eE][+-]?[0-9]+)? of at most [maximumNumberLength] characters
     * (json-value's own cap). Checked by hand in one pass, so a 4 MB run costs linear time.
     */
    private fun requireJsonLiteral(text: String, start: Int, end: Int) {
        val length = end - start
        if (length == 4 && (text.startsWith("true", start) || text.startsWith("null", start))) return
        if (length == 5 && text.startsWith("false", start)) return
        if (length > maximumNumberLength) throw IllegalArgumentException("invalid JSON report")
        var index = start
        fun digits(): Int {
            val from = index
            while (index < end && text[index] in '0'..'9') index++
            return index - from
        }
        if (index < end && text[index] == '-') index++
        when {
            index < end && text[index] == '0' -> index++
            digits() == 0 -> throw IllegalArgumentException("invalid JSON report")
        }
        if (index < end && text[index] == '.') {
            index++
            if (digits() == 0) throw IllegalArgumentException("invalid JSON report")
        }
        if (index < end && (text[index] == 'e' || text[index] == 'E')) {
            index++
            if (index < end && (text[index] == '+' || text[index] == '-')) index++
            if (digits() == 0) throw IllegalArgumentException("invalid JSON report")
        }
        if (index != end) throw IllegalArgumentException("invalid JSON report")
    }

    /**
     * Throws if any object in already-valid JSON text repeats a key. It walks the text once,
     * keeping one key set per open object. Strings are skipped by hand (a backslash hides the
     * next character), and a string is a key exactly when it follows "{" or "," inside an object.
     * Keys with escapes are decoded inline so that "a" and "\u0061" count as the same key.
     */
    private fun rejectDuplicateKeys(text: String) {
        val open = ArrayList<MutableSet<String>?>() // one entry per open container; null for an array
        var expectKey = false
        var index = 0
        while (index < text.length) {
            when (text[index]) {
                '{' -> { open.add(HashSet()); expectKey = true }
                '[' -> { open.add(null); expectKey = false }
                '}', ']' -> { open.removeAt(open.size - 1); expectKey = false }
                ',' -> expectKey = open.isNotEmpty() && open.last() != null
                '"' -> {
                    var end = index + 1
                    var escaped = false
                    while (text[end] != '"') { if (text[end] == '\\') { escaped = true; end++ }; end++ }
                    if (expectKey) {
                        val key = if (escaped) unescape(text, index + 1, end) else text.substring(index + 1, end)
                        require(open.last()!!.add(key)) { "duplicate JSON object key" }
                        expectKey = false
                    }
                    index = end
                }
            }
            index++
        }
    }

    /** Decodes the RFC 8259 escapes of an already-validated string body. */
    private fun unescape(text: String, from: Int, to: Int): String {
        val out = StringBuilder(to - from)
        var index = from
        while (index < to) {
            val character = text[index]
            if (character != '\\') { out.append(character); index++; continue }
            when (val escape = text[++index]) {
                'b' -> out.append('\b')
                'f' -> out.append('\u000C')
                'n' -> out.append('\n')
                'r' -> out.append('\r')
                't' -> out.append('\t')
                'u' -> { out.append(text.substring(index + 1, index + 5).toInt(16).toChar()); index += 4 }
                else -> out.append(escape) // quote, backslash, slash
            }
            index++
        }
        return out.toString()
    }

    /** Reads no more than the replay byte budget from a caller-selected report path. */
    internal fun readFile(path: Path): String {
        val bytes = Files.newInputStream(path).use { input: InputStream -> input.readNBytes(maximumJsonBytes + 1) }
        require(bytes.size <= maximumJsonBytes) { "report exceeds the 4 MiB JSON limit" }
        return try {
            StandardCharsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .decode(ByteBuffer.wrap(bytes)).toString()
        } catch (error: CharacterCodingException) {
            throw IllegalArgumentException("report must be valid UTF-8", error)
        }
    }

    private fun checkTextSize(text: String) {
        if (text.length > maximumJsonBytes) throw IllegalArgumentException("report exceeds the 4 MiB JSON limit")
        try {
            val encoded = StandardCharsets.UTF_8.newEncoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .encode(CharBuffer.wrap(text))
            require(encoded.remaining() <= maximumJsonBytes) { "report exceeds the 4 MiB JSON limit" }
        } catch (error: CharacterCodingException) {
            throw IllegalArgumentException("report JSON must be valid Unicode", error)
        }
    }

    private fun validateNodeBudget(root: JsonValue) {
        val pending = ArrayDeque<JsonValue>()
        pending.addLast(root)
        var nodes = 0
        while (pending.isNotEmpty()) {
            val node = pending.removeLast()
            nodes++
            require(nodes <= maximumJsonNodes) { "report exceeds the JSON value limit" }
            for (child in children(node)) {
                require(nodes + pending.size < maximumJsonNodes) { "report exceeds the JSON value limit" }
                pending.addLast(child)
            }
        }
    }

    private fun children(node: JsonValue): Collection<JsonValue> = when (node) {
        is JsonObject -> node.pairs().values
        is JsonArray -> node.elements()
        else -> emptyList()
    }

    private fun checkAnalysis(node: JsonValue?, want: Analysis) {
        require(node is JsonObject && names(node) == setOf("ratio", "interval", "verdict")) { "invalid analysis fields" }
        require(number(node, "ratio").toBits() == want.ratio.toBits()) { "analysis ratio does not match raw pairs" }
        require(string(node, "verdict") == want.verdict) { "analysis verdict does not match raw pairs" }
        val interval = node.get("interval")
        if (!want.hasInterval) require(interval is JsonNull) { "analysis interval should be null" }
        else {
            val bounds = (interval as? JsonArray)?.elements()
            require(bounds != null && bounds.size == 2 && bounds[0] is JsonNumber && bounds[1] is JsonNumber &&
                (bounds[0] as JsonNumber).doubleValue().toBits() == want.low!!.toBits() &&
                (bounds[1] as JsonNumber).doubleValue().toBits() == want.high!!.toBits()) {
                "analysis interval does not match raw pairs"
            }
        }
    }
    private fun names(node: JsonObject): Set<String> = node.pairs().keys.toSet()
    private fun isValidWorkload(workload: String): Boolean {
        if ('\u0000' in workload) return false
        var hasNonWhitespace = false
        var index = 0
        while (index < workload.length) {
            val character = workload[index]
            when {
                Character.isHighSurrogate(character) -> {
                    if (index + 1 >= workload.length || !Character.isLowSurrogate(workload[index + 1])) return false
                    index++
                    hasNonWhitespace = true
                }
                Character.isLowSurrogate(character) -> return false
                character != ' ' && character !in '\t'..'\r' -> hasNonWhitespace = true
            }
            index++
        }
        return hasNonWhitespace
    }
    private fun string(node: JsonObject, name: String): String {
        val value = node.get(name)
        require(value is JsonString) { "$name must be a string" }
        return value.value()
    }
    private fun metadataString(node: JsonObject, name: String): String {
        val value = string(node, name)
        require(value.isNotEmpty()) { "$name must not be empty" }
        require('\u0000' !in value) { "$name must not contain NUL" }
        return value
    }
    /** Integers that do not fit a signed 64-bit long are BigInteger in json-value; decimals are Double. */
    private fun long(node: JsonObject, name: String, min: Long, max: Long): Long {
        val value = (node.get(name) as? JsonNumber)?.value()
        require(value is Long) { "$name must be an exact signed 64-bit integer" }
        require(value in min..max) { "$name is outside its allowed range" }
        return value
    }
    private fun int(node: JsonObject, name: String, min: Int, max: Int): Int = long(node, name, min.toLong(), max.toLong()).toInt()
    private fun number(node: JsonObject, name: String): Double {
        val value = node.get(name)
        require(value is JsonNumber && value.doubleValue().isFinite()) { "$name must be finite number" }
        return value.doubleValue()
    }
}
