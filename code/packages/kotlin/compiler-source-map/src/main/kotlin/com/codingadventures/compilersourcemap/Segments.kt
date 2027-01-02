package com.codingadventures.compilersourcemap

import java.util.Collections

/** Maps source positions to AST node identifiers. */
class SourceToAst(
    val maxEntries: Int = Constants.MAX_ENTRIES_PER_SEGMENT,
) {
    data class Entry(
        val pos: SourcePosition,
        val astNodeId: Int,
    )

    private val internalEntries = mutableListOf<Entry>()

    val entries: List<Entry>
        get() = Collections.unmodifiableList(internalEntries.toList())

    fun add(pos: SourcePosition?, astNodeId: Int) {
        if (pos == null) {
            throw CompilerSourceMapException.InvalidPositionException()
        }
        Validators.validateIdentifier(astNodeId)
        if (internalEntries.size >= maxEntries) {
            throw CompilerSourceMapException.BudgetExceededException()
        }
        internalEntries.add(Entry(pos, astNodeId))
    }

    fun lookupByNodeId(astNodeId: Int): SourcePosition? {
        Validators.validateIdentifier(astNodeId)
        return internalEntries.firstOrNull { it.astNodeId == astNodeId }?.pos
    }
}

/** Maps AST node identifiers to IR instruction identifiers. */
class AstToIr(
    val maxEntries: Int = Constants.MAX_ENTRIES_PER_SEGMENT,
    val maxIdsPerEntry: Int = Constants.MAX_IR_IDS_PER_ENTRY,
) {
    data class Entry(
        val astNodeId: Int,
        val irIds: List<Int>,
    )

    private val internalEntries = mutableListOf<Entry>()

    val entries: List<Entry>
        get() = Collections.unmodifiableList(internalEntries.toList())

    fun add(astNodeId: Int, irIds: List<Int?>?) {
        Validators.validateIdentifier(astNodeId)
        val immutableIds = Validators.copyAndValidateIds(irIds, maxIdsPerEntry)
        if (internalEntries.size >= maxEntries) {
            throw CompilerSourceMapException.BudgetExceededException()
        }
        internalEntries.add(Entry(astNodeId, immutableIds))
    }

    fun lookupByAstNodeId(astNodeId: Int): List<Int>? {
        Validators.validateIdentifier(astNodeId)
        val entry = internalEntries.firstOrNull { it.astNodeId == astNodeId } ?: return null
        return Collections.unmodifiableList(entry.irIds.toList())
    }

    fun lookupByIrId(irId: Int): Int? {
        Validators.validateIdentifier(irId)
        return internalEntries.firstOrNull { irId in it.irIds }?.astNodeId
    }
}

/** Tracks IR-to-IR mappings and idempotent deletions for one optimizer pass. */
class IrToIr(
    val passName: String,
    val maxEntries: Int = Constants.MAX_ENTRIES_PER_SEGMENT,
    val maxIdsPerEntry: Int = Constants.MAX_IR_IDS_PER_ENTRY,
) {
    data class Entry(
        val originalId: Int,
        val newIds: List<Int>,
    )

    private val internalEntries = mutableListOf<Entry>()
    private val deletedSet = mutableSetOf<Int>()
    private val mappedOriginals = mutableSetOf<Int>()

    init {
        if (!Validators.isValidUtf16Text(passName, Constants.MAX_PASS_NAME_LENGTH)) {
            throw CompilerSourceMapException.InvalidPassNameException()
        }
    }

    val entries: List<Entry>
        get() = Collections.unmodifiableList(internalEntries.toList())

    val deleted: Set<Int>
        get() = Collections.unmodifiableSet(deletedSet.toSet())

    fun isDeleted(originalId: Int): Boolean = originalId in deletedSet

    fun addMapping(originalId: Int, newIds: List<Int?>?) {
        Validators.validateIdentifier(originalId)
        if (originalId in deletedSet) {
            throw CompilerSourceMapException.ConflictingMappingException()
        }
        val immutableNewIds = Validators.copyAndValidateIds(newIds, maxIdsPerEntry)
        if (internalEntries.size >= maxEntries) {
            throw CompilerSourceMapException.BudgetExceededException()
        }
        mappedOriginals.add(originalId)
        internalEntries.add(Entry(originalId, immutableNewIds))
    }

    fun addDeletion(originalId: Int) {
        Validators.validateIdentifier(originalId)
        if (originalId in mappedOriginals) {
            throw CompilerSourceMapException.ConflictingMappingException()
        }
        if (originalId in deletedSet) {
            return
        }
        if (internalEntries.size >= maxEntries) {
            throw CompilerSourceMapException.BudgetExceededException()
        }
        deletedSet.add(originalId)
        internalEntries.add(Entry(originalId, emptyList()))
    }

    fun lookupByOriginalId(originalId: Int): List<Int>? {
        Validators.validateIdentifier(originalId)
        if (originalId in deletedSet) {
            return null
        }
        val entry = internalEntries.firstOrNull { it.originalId == originalId } ?: return null
        return Collections.unmodifiableList(entry.newIds.toList())
    }

    fun lookupByNewId(newId: Int): Int? {
        Validators.validateIdentifier(newId)
        for (entry in internalEntries) {
            if (entry.originalId in deletedSet) {
                continue
            }
            if (newId in entry.newIds) {
                return entry.originalId
            }
        }
        return null
    }

    companion object {
        fun validated(
            passName: String?,
            maxEntries: Int = Constants.MAX_ENTRIES_PER_SEGMENT,
            maxIdsPerEntry: Int = Constants.MAX_IR_IDS_PER_ENTRY,
        ): IrToIr {
            if (passName == null) {
                throw CompilerSourceMapException.InvalidPassNameException()
            }
            return IrToIr(passName, maxEntries, maxIdsPerEntry)
        }
    }
}

/** Maps final IR instruction identifiers to overflow-safe machine-code spans. */
class IrToMachineCode(
    val maxEntries: Int = Constants.MAX_ENTRIES_PER_SEGMENT,
) {
    data class Span(
        val mcOffset: Int,
        val mcLength: Int,
    )

    data class Entry(
        val irId: Int,
        val mcOffset: Int,
        val mcLength: Int,
    )

    private val internalEntries = mutableListOf<Entry>()

    val entries: List<Entry>
        get() = Collections.unmodifiableList(internalEntries.toList())

    fun add(irId: Int, mcOffset: Int, mcLength: Int) {
        Validators.validateIdentifier(irId)
        Validators.validateSpanRange(mcOffset, mcLength)
        if (internalEntries.size >= maxEntries) {
            throw CompilerSourceMapException.BudgetExceededException()
        }
        internalEntries.add(Entry(irId, mcOffset, mcLength))
    }

    fun lookupByIrId(irId: Int): Span? {
        Validators.validateIdentifier(irId)
        val entry = internalEntries.firstOrNull { it.irId == irId } ?: return null
        return Span(entry.mcOffset, entry.mcLength)
    }

    fun lookupByMcOffset(offset: Int): Int? {
        Validators.validateSpanValue(offset)
        for (entry in internalEntries) {
            if (entry.mcLength > Constants.MIN_NON_NEGATIVE &&
                offset >= entry.mcOffset &&
                offset - entry.mcOffset < entry.mcLength
            ) {
                return entry.irId
            }
        }
        return null
    }
}
