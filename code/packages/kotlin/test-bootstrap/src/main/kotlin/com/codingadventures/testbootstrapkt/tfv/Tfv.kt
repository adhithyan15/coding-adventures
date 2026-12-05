package com.codingadventures.testbootstrapkt.tfv

import com.codingadventures.testbootstrap.tfv.Tfv as JTfv
import com.codingadventures.testbootstrap.tfv.TfvRecord as JTfvRecord
import com.codingadventures.testbootstrap.tfv.TfvValue as JTfvValue
import java.math.BigInteger

/*
 * Kotlin TFV v1 AST, strict parser, canonical encoder, and deep-equality
 * surface (TF01g section 4).
 *
 * The strict parser, canonical encoder, IEEE-754 canonicalisation, and
 * deep-equality matrix are owned by the shared JVM engine in
 * `com.codingadventures.testbootstrap.tfv.Tfv` so Java and Kotlin cannot drift.
 * Kotlin provides idiomatic sealed types (`TfvValue`), unsigned conversions
 * (`asU64`, `fromKotlin`), and `when`-exhaustive pattern matching.
 */

/**
 * Typed AST of a TFV v1 value (TF01 section 2.2).
 *
 * ```text
 *   N                  -> Null
 *   T / F              -> Bool
 *   I<int>             -> Int     (arbitrary-precision BigInteger, <= 1,000 digits)
 *   D<16 hex>          -> F64     (exact IEEE-754 bits, preserving -0.0 and NaN payloads)
 *   X<hex>             -> Bytes   (defensively copied byte array)
 *   S<hex>             -> Text    (strict UTF-8 string)
 *   L<n> v1..vn        -> ListVal (immutable ordered list)
 *   M<n> k1 v1..kn vn  -> MapVal  (immutable ordered entries with deep-equal-distinct keys)
 * ```
 *
 * Note: structural `equals` on [F64] compares raw bits, whereas TF01 deep
 * equality ([Tfv.valuesEqual]) canonicalises every NaN payload to a single
 * equivalence class while keeping `-0.0` distinct from `+0.0`.
 */
sealed interface TfvValue {
    /** TFV null (`N`). */
    data object Null : TfvValue

    /** TFV boolean (`T` or `F`). */
    data class Bool(val value: Boolean) : TfvValue

    /**
     * TFV integer (`I<int>`), backed by [BigInteger] and bounded to at most
     * [Tfv.MAX_INT_DIGITS] decimal digits (sign excluded).
     */
    class Int(val value: BigInteger) : TfvValue {
        init {
            val digits = value.abs().toString().length
            require(digits <= Tfv.MAX_INT_DIGITS) {
                "integer of $digits digits exceeds ${Tfv.MAX_INT_DIGITS}"
            }
        }

        override fun equals(other: Any?): Boolean = other is Int && value == other.value
        override fun hashCode(): kotlin.Int = value.hashCode()
        override fun toString(): String = "Int($value)"
    }

    /**
     * TFV 64-bit IEEE-754 float (`D<16 hex>`), carrying the exact raw 64-bit
     * pattern so `-0.0` and distinct NaN payloads survive round-trips.
     */
    data class F64(val bits: Long) : TfvValue

    /** TFV byte sequence (`X<hex>`), defensively copied on construction and access. */
    class Bytes(raw: ByteArray) : TfvValue {
        private val data: ByteArray = raw.clone()

        /** Returns a fresh defensive copy of the underlying bytes. */
        fun bytes(): ByteArray = data.clone()

        override fun equals(other: Any?): Boolean = other is Bytes && data.contentEquals(other.data)
        override fun hashCode(): kotlin.Int = data.contentHashCode()
        override fun toString(): String = "Bytes(size=${data.size})"
    }

    /** TFV UTF-8 text (`S<hex>`). */
    data class Text(val value: String) : TfvValue

    /** TFV ordered list (`L<n> ...`). */
    class ListVal(items: List<TfvValue>) : TfvValue {
        val items: List<TfvValue> = items.toList()

        override fun equals(other: Any?): Boolean = other is ListVal && items == other.items
        override fun hashCode(): kotlin.Int = items.hashCode()
        override fun toString(): String = "ListVal($items)"
    }

    /** TFV ordered map (`M<n> ...`) whose keys are pairwise non-deep-equal. */
    class MapVal(entries: List<Entry>) : TfvValue {
        /** One key/value pair inside a [MapVal]. */
        data class Entry(val key: TfvValue, val value: TfvValue)

        val entries: List<Entry> = entries.toList()

        override fun equals(other: Any?): Boolean = other is MapVal && entries == other.entries
        override fun hashCode(): kotlin.Int = entries.hashCode()
        override fun toString(): String = "MapVal($entries)"
    }

    val isNull: Boolean get() = this is Null

    fun asBool(): Boolean? = (this as? Bool)?.value

    fun asBigInteger(): BigInteger? = (this as? Int)?.value

    /** Returns this integer as an unsigned 64-bit [ULong] if it lies in `[0, 2^64 - 1]`. */
    fun asU64(): ULong? {
        val bi = (this as? Int)?.value ?: return null
        if (bi.signum() < 0 || bi.bitLength() > 64) return null
        return bi.toLong().toULong()
    }

    fun asF64Bits(): Long? = (this as? F64)?.bits

    fun asBytes(): ByteArray? = (this as? Bytes)?.bytes()

    fun asText(): String? = (this as? Text)?.value

    fun asList(): List<TfvValue>? = (this as? ListVal)?.items

    fun asMap(): List<MapVal.Entry>? = (this as? MapVal)?.entries

    /** Converts this AST node into the shared Java engine's [JTfvValue]. */
    fun toJava(): JTfvValue =
        when (this) {
            Null -> JTfvValue.NULL
            is Bool -> JTfvValue.of(value)
            is Int -> JTfvValue.of(value)
            is F64 -> JTfvValue.f64Bits(bits)
            is Bytes -> JTfvValue.bytes(bytes())
            is Text -> JTfvValue.text(value)
            is ListVal -> JTfvValue.list(items.map { it.toJava() })
            is MapVal -> JTfvValue.MapVal(entries.map { JTfvValue.MapVal.Entry(it.key.toJava(), it.value.toJava()) })
        }

    companion object {
        val NULL: Null = Null
        val TRUE: Bool = Bool(true)
        val FALSE: Bool = Bool(false)

        fun ofNull(): Null = Null
        fun of(value: Boolean): Bool = if (value) TRUE else FALSE
        fun of(value: Long): Int = Int(BigInteger.valueOf(value))
        fun of(value: BigInteger): Int = Int(value)
        fun f64(value: Double): F64 = F64(java.lang.Double.doubleToRawLongBits(value))
        fun f64Bits(rawBits: Long): F64 = F64(rawBits)
        fun bytes(value: ByteArray): Bytes = Bytes(value)
        fun text(value: String): Text = Text(value)
        fun list(items: List<TfvValue>): ListVal = ListVal(items)
        fun list(vararg items: TfvValue): ListVal = ListVal(items.toList())
        fun entry(key: TfvValue, value: TfvValue): MapVal.Entry = MapVal.Entry(key, value)

        /**
         * Constructs a [MapVal], rejecting duplicate keys under TF01 deep
         * equality (such as two distinct NaN bit patterns).
         */
        fun map(entries: List<MapVal.Entry>): MapVal {
            val jMap = JTfvValue.map(entries.map { JTfvValue.MapVal.Entry(it.key.toJava(), it.value.toJava()) })
            return fromJava(jMap) as MapVal
        }

        /** Wraps a Java engine [JTfvValue] into the Kotlin AST. */
        fun fromJava(j: JTfvValue): TfvValue =
            when (j) {
                is JTfvValue.Null -> Null
                is JTfvValue.Bool -> of(j.value())
                is JTfvValue.Int -> Int(j.value())
                is JTfvValue.F64 -> F64(j.bits())
                is JTfvValue.Bytes -> Bytes(j.value())
                is JTfvValue.Text -> Text(j.value())
                is JTfvValue.ListVal -> ListVal(j.items().map { fromJava(it) })
                is JTfvValue.MapVal -> MapVal(j.entries().map { MapVal.Entry(fromJava(it.key()), fromJava(it.value())) })
            }
    }
}

/** One record line of a TFV v1 file (TF01 section 2.1): an id and its ordered named fields. */
class TfvRecord(val id: String, fields: List<Field>) {
    /** One named field inside a [TfvRecord]. */
    data class Field(val name: String, val value: TfvValue)

    val fields: List<Field> = fields.toList()

    /** Returns the value of the field named [name], or `null` if absent. */
    fun field(name: String): TfvValue? = fields.firstOrNull { it.name == name }?.value

    override fun equals(other: Any?): Boolean =
        other is TfvRecord && id == other.id && fields == other.fields

    override fun hashCode(): kotlin.Int = 31 * id.hashCode() + fields.hashCode()

    override fun toString(): String = "TfvRecord(id=$id, fields=$fields)"
}

/**
 * Strict parser, validator, canonical encoder, and deep-equality engine for
 * TFV v1 (TF01g section 4), delegating bit-exact parsing and comparison to
 * the shared JVM engine.
 */
object Tfv {
    const val HEADER: String = JTfv.HEADER
    const val MAX_DEPTH: kotlin.Int = JTfv.MAX_DEPTH
    const val MAX_INT_DIGITS: kotlin.Int = JTfv.MAX_INT_DIGITS
    const val MAX_INPUT: kotlin.Int = JTfv.MAX_INPUT
    const val CANONICAL_NAN_BITS: Long = JTfv.CANONICAL_NAN_BITS

    /** Thrown when a TFV v1 document violates syntax, UTF-8, depth, or digit bounds. */
    class InvalidTfvException(message: String, val line: kotlin.Int = 0) : RuntimeException(message)

    /** True when [text] is a well-formed TFV v1 document. Never throws. */
    fun isValid(text: String?): Boolean = JTfv.isValid(text)

    /** Validates [text] as a TFV v1 document within [MAX_INPUT] chars, throwing [InvalidTfvException] on error. */
    fun validate(text: String?) {
        try {
            JTfv.validate(text)
        } catch (e: JTfv.InvalidTfvException) {
            throw InvalidTfvException(e.message ?: "invalid TFV", e.line())
        }
    }

    /** Parses a TFV v1 document into an immutable list of [TfvRecord]s, throwing [InvalidTfvException] on error. */
    fun parseFile(text: String?): List<TfvRecord> {
        val parsed: List<JTfvRecord> =
            try {
                JTfv.parseFile(text)
            } catch (e: JTfv.InvalidTfvException) {
                throw InvalidTfvException(e.message ?: "invalid TFV", e.line())
            }
        return parsed.map { rec ->
            TfvRecord(rec.id(), rec.fields().map { f -> TfvRecord.Field(f.name(), TfvValue.fromJava(f.value())) })
        }
    }

    /** Emits canonical TFV v1 token notation for [value]. */
    fun encode(value: TfvValue): String = JTfv.encode(value.toJava())

    /** Emits a canonical TFV v1 record line (`<id> R<n> K<field> <val> ...`). */
    fun encodeRecord(record: TfvRecord): String {
        val sb = StringBuilder()
        sb.append(record.id).append(" R").append(record.fields.size)
        for (field in record.fields) {
            sb.append(" K").append(field.name).append(' ').append(encode(field.value))
        }
        return sb.toString()
    }

    /** Collapses every IEEE-754 NaN bit pattern to [CANONICAL_NAN_BITS], leaving `-0.0` distinct from `+0.0`. */
    fun canonicalF64Bits(rawBits: Long): Long = JTfv.canonicalF64Bits(rawBits)

    /** True iff [a] and [b] share canonical IEEE-754 64-bit bit patterns (`NaN == NaN`, `-0.0 != +0.0`). */
    fun f64Equals(a: Double, b: Double): Boolean = JTfv.f64Equals(a, b)

    /** TF01 section 3.1 deep equality over [TfvValue] trees. */
    fun valuesEqual(a: TfvValue, b: TfvValue): Boolean = JTfv.valuesEqual(a.toJava(), b.toJava())

    /**
     * Converts common Kotlin/JVM values (including unsigned integers [UByte],
     * [UShort], [UInt], [ULong], [Pair], [Triple], primitive arrays, [Iterable],
     * [Map], and [TfvValue]) into a [TfvValue], bounded by [MAX_DEPTH].
     */
    fun fromKotlin(value: Any?): TfvValue = fromKotlin(value, 0)

    private fun fromKotlin(value: Any?, depth: kotlin.Int): TfvValue =
        when (value) {
            null -> TfvValue.NULL
            is TfvValue -> value
            is JTfvValue -> TfvValue.fromJava(value)
            is Boolean -> TfvValue.of(value)
            is Byte, is Short, is kotlin.Int, is Long -> TfvValue.of((value as Number).toLong())
            is UByte -> TfvValue.of(BigInteger.valueOf(value.toLong()))
            is UShort -> TfvValue.of(BigInteger.valueOf(value.toLong()))
            is UInt -> TfvValue.of(BigInteger.valueOf(value.toLong()))
            is ULong -> TfvValue.of(BigInteger(java.lang.Long.toUnsignedString(value.toLong())))
            is BigInteger -> TfvValue.of(value)
            is Float -> TfvValue.f64(value.toDouble())
            is Double -> TfvValue.f64(value)
            is ByteArray -> TfvValue.bytes(value)
            is String -> TfvValue.text(value)
            is Pair<*, *> -> {
                requireDepth(depth)
                TfvValue.list(listOf(fromKotlin(value.first, depth + 1), fromKotlin(value.second, depth + 1)))
            }
            is Triple<*, *, *> -> {
                requireDepth(depth)
                TfvValue.list(
                    listOf(
                        fromKotlin(value.first, depth + 1),
                        fromKotlin(value.second, depth + 1),
                        fromKotlin(value.third, depth + 1),
                    ),
                )
            }
            is Iterable<*> -> {
                requireDepth(depth)
                TfvValue.list(value.map { fromKotlin(it, depth + 1) })
            }
            is Array<*> -> {
                requireDepth(depth)
                TfvValue.list(value.map { fromKotlin(it, depth + 1) })
            }
            is IntArray -> {
                requireDepth(depth)
                TfvValue.list(value.map { TfvValue.of(it.toLong()) })
            }
            is LongArray -> {
                requireDepth(depth)
                TfvValue.list(value.map { TfvValue.of(it) })
            }
            is DoubleArray -> {
                requireDepth(depth)
                TfvValue.list(value.map { TfvValue.f64(it) })
            }
            is FloatArray -> {
                requireDepth(depth)
                TfvValue.list(value.map { TfvValue.f64(it.toDouble()) })
            }
            is BooleanArray -> {
                requireDepth(depth)
                TfvValue.list(value.map { TfvValue.of(it) })
            }
            is ShortArray -> {
                requireDepth(depth)
                TfvValue.list(value.map { TfvValue.of(it.toLong()) })
            }
            is Map<*, *> -> {
                requireDepth(depth)
                val entries = value.entries.map { (k, v) ->
                    TfvValue.MapVal.Entry(fromKotlin(k, depth + 1), fromKotlin(v, depth + 1))
                }
                TfvValue.map(entries)
            }
            else -> throw IllegalArgumentException("unsupported value type: ${value::class.java.name}")
        }

    private fun requireDepth(depth: kotlin.Int) {
        if (depth >= MAX_DEPTH) {
            throw IllegalArgumentException("nesting deeper than $MAX_DEPTH")
        }
    }
}
