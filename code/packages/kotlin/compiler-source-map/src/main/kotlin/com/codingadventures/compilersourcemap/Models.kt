package com.codingadventures.compilersourcemap

import java.util.Collections

internal object Validators {
    fun isValidUtf16Text(value: String?, maxLength: Int): Boolean {
        if (value == null || value.isEmpty() || value.length > maxLength) {
            return false
        }
        var index = 0
        while (index < value.length) {
            val unit = value[index].code
            if (unit == Constants.CHAR_NUL) {
                return false
            }
            if (unit in Constants.HIGH_SURROGATE_START..Constants.HIGH_SURROGATE_END) {
                if (index + 1 >= value.length) {
                    return false
                }
                val next = value[index + 1].code
                if (next !in Constants.LOW_SURROGATE_START..Constants.LOW_SURROGATE_END) {
                    return false
                }
                index += 2
                continue
            }
            if (unit in Constants.LOW_SURROGATE_START..Constants.LOW_SURROGATE_END) {
                return false
            }
            index += 1
        }
        return true
    }

    fun validateIdentifier(value: Int) {
        if (value < Constants.MIN_NON_NEGATIVE) {
            throw CompilerSourceMapException.InvalidIdentifierException()
        }
    }

    fun validateSpanValue(value: Int) {
        if (value < Constants.MIN_NON_NEGATIVE) {
            throw CompilerSourceMapException.InvalidSpanException()
        }
    }

    fun validateSpanRange(mcOffset: Int, mcLength: Int) {
        validateSpanValue(mcOffset)
        validateSpanValue(mcLength)
        if (mcOffset > Constants.MAX_SAFE_INT32 - mcLength) {
            throw CompilerSourceMapException.InvalidSpanException()
        }
    }

    fun copyAndValidateIds(ids: List<Int?>?, maxIdsPerEntry: Int): List<Int> {
        if (ids == null) {
            throw CompilerSourceMapException.InvalidIdentifierException()
        }
        if (ids.size > maxIdsPerEntry) {
            throw CompilerSourceMapException.BudgetExceededException()
        }
        val copied = ArrayList<Int>(ids.size)
        for (id in ids) {
            if (id == null) {
                throw CompilerSourceMapException.InvalidIdentifierException()
            }
            validateIdentifier(id)
            copied.add(id)
        }
        return Collections.unmodifiableList(copied)
    }
}

/** Validated source location in a compiler input file. */
data class SourcePosition(
    val file: String,
    val line: Int,
    val column: Int,
    val length: Int,
) {
    init {
        if (!Validators.isValidUtf16Text(file, Constants.MAX_FILE_LENGTH) ||
            line < Constants.MIN_LINE_OR_COLUMN ||
            column < Constants.MIN_LINE_OR_COLUMN ||
            length < Constants.MIN_NON_NEGATIVE
        ) {
            throw CompilerSourceMapException.InvalidPositionException()
        }
    }

    override fun toString(): String = "$file:$line:$column (len=$length)"

    companion object {
        fun validated(file: String?, line: Int, column: Int, length: Int): SourcePosition {
            if (file == null) {
                throw CompilerSourceMapException.InvalidPositionException()
            }
            return SourcePosition(file, line, column, length)
        }
    }
}
