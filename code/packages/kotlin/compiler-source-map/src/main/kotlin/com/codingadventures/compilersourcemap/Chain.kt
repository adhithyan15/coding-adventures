package com.codingadventures.compilersourcemap

import java.util.Collections

/** Composes source->AST->IR->(optimizer passes)->machine-code mappings. */
class SourceMapChain(
    val sourceToAst: SourceToAst = SourceToAst(),
    val astToIr: AstToIr = AstToIr(),
    var irToMachineCode: IrToMachineCode? = null,
    val maxPasses: Int = Constants.MAX_OPTIMIZER_PASSES,
    val maxFanOut: Int = Constants.MAX_COMPOSITE_FAN_OUT,
) {
    private val passes = mutableListOf<IrToIr>()

    val irToIr: List<IrToIr>
        get() = Collections.unmodifiableList(passes.toList())

    fun addOptimizerPass(segment: IrToIr?) {
        if (segment == null) {
            throw CompilerSourceMapException.InvalidPassNameException()
        }
        if (passes.size >= maxPasses) {
            throw CompilerSourceMapException.BudgetExceededException()
        }
        passes.add(segment)
    }

    fun sourceToMc(pos: SourcePosition?): List<IrToMachineCode.Entry>? {
        if (pos == null) {
            throw CompilerSourceMapException.InvalidPositionException()
        }
        val mc = irToMachineCode ?: return null

        val astNodeId =
            sourceToAst.entries
                .firstOrNull {
                    it.pos.file == pos.file &&
                        it.pos.line == pos.line &&
                        it.pos.column == pos.column
                }?.astNodeId ?: return null

        val initialIrIds = astToIr.lookupByAstNodeId(astNodeId)
        if (initialIrIds == null || initialIrIds.isEmpty()) {
            return null
        }

        var currentIds = initialIrIds.toMutableList()
        for (pass in passes) {
            val nextIds = mutableListOf<Int>()
            for (id in currentIds) {
                if (pass.isDeleted(id)) {
                    continue
                }
                val mapped = pass.lookupByOriginalId(id)
                if (mapped != null) {
                    if (nextIds.size > maxFanOut - mapped.size) {
                        throw CompilerSourceMapException.BudgetExceededException()
                    }
                    nextIds.addAll(mapped)
                }
            }
            currentIds = nextIds
            if (currentIds.isEmpty()) {
                return null
            }
        }

        val results = mutableListOf<IrToMachineCode.Entry>()
        for (id in currentIds) {
            val span = mc.lookupByIrId(id)
            if (span != null) {
                results.add(IrToMachineCode.Entry(id, span.mcOffset, span.mcLength))
            }
        }
        if (results.isEmpty()) {
            return null
        }
        return Collections.unmodifiableList(results)
    }

    fun mcToSource(mcOffset: Int): SourcePosition? {
        Validators.validateSpanValue(mcOffset)
        val mc = irToMachineCode ?: return null
        var currentId = mc.lookupByMcOffset(mcOffset) ?: return null

        for (i in passes.size - 1 downTo 0) {
            currentId = passes[i].lookupByNewId(currentId) ?: return null
        }

        val astNodeId = astToIr.lookupByIrId(currentId) ?: return null
        return sourceToAst.lookupByNodeId(astNodeId)
    }
}
