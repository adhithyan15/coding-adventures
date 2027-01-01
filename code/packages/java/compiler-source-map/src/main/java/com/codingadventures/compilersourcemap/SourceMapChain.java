package com.codingadventures.compilersourcemap;

import java.util.ArrayList;
import java.util.List;

/** Composes source->AST->IR->(optimizer passes)->machine-code mappings. */
public final class SourceMapChain {
    private final SourceToAst sourceToAst;
    private final AstToIr astToIr;
    private final int maxPasses;
    private final int maxFanOut;
    private final List<IrToIr> irToIr = new ArrayList<>();
    private IrToMachineCode irToMachineCode;

    public SourceMapChain() {
        this(
                new SourceToAst(),
                new AstToIr(),
                null,
                Constants.MAX_OPTIMIZER_PASSES,
                Constants.MAX_COMPOSITE_FAN_OUT);
    }

    public SourceMapChain(
            SourceToAst sourceToAst,
            AstToIr astToIr,
            IrToMachineCode irToMachineCode,
            int maxPasses,
            int maxFanOut) {
        this.sourceToAst = sourceToAst == null ? new SourceToAst() : sourceToAst;
        this.astToIr = astToIr == null ? new AstToIr() : astToIr;
        this.irToMachineCode = irToMachineCode;
        this.maxPasses = maxPasses;
        this.maxFanOut = maxFanOut;
    }

    public SourceToAst sourceToAst() {
        return sourceToAst;
    }

    public AstToIr astToIr() {
        return astToIr;
    }

    public IrToMachineCode irToMachineCode() {
        return irToMachineCode;
    }

    public void setIrToMachineCode(IrToMachineCode irToMachineCode) {
        this.irToMachineCode = irToMachineCode;
    }

    public List<IrToIr> irToIr() {
        return List.copyOf(irToIr);
    }

    public int maxPasses() {
        return maxPasses;
    }

    public int maxFanOut() {
        return maxFanOut;
    }

    public void addOptimizerPass(IrToIr segment) {
        if (segment == null) {
            throw new CompilerSourceMapException.InvalidPassNameException();
        }
        if (irToIr.size() >= maxPasses) {
            throw new CompilerSourceMapException.BudgetExceededException();
        }
        irToIr.add(segment);
    }

    public List<IrToMachineCode.Entry> sourceToMc(SourcePosition pos) {
        if (pos == null) {
            throw new CompilerSourceMapException.InvalidPositionException();
        }
        IrToMachineCode mc = irToMachineCode;
        if (mc == null) {
            return null;
        }

        Integer astNodeId = null;
        for (SourceToAst.Entry entry : sourceToAst.entries()) {
            if (entry.pos().file().equals(pos.file())
                    && entry.pos().line() == pos.line()
                    && entry.pos().column() == pos.column()) {
                astNodeId = entry.astNodeId();
                break;
            }
        }
        if (astNodeId == null) {
            return null;
        }

        List<Integer> initialIrIds = astToIr.lookupByAstNodeId(astNodeId);
        if (initialIrIds == null || initialIrIds.isEmpty()) {
            return null;
        }

        List<Integer> currentIds = new ArrayList<>(initialIrIds);
        for (IrToIr pass : irToIr) {
            List<Integer> nextIds = new ArrayList<>();
            for (Integer id : currentIds) {
                if (pass.isDeleted(id)) {
                    continue;
                }
                List<Integer> mapped = pass.lookupByOriginalId(id);
                if (mapped != null) {
                    if (nextIds.size() > maxFanOut - mapped.size()) {
                        throw new CompilerSourceMapException.BudgetExceededException();
                    }
                    nextIds.addAll(mapped);
                }
            }
            currentIds = nextIds;
            if (currentIds.isEmpty()) {
                return null;
            }
        }

        List<IrToMachineCode.Entry> results = new ArrayList<>();
        for (Integer id : currentIds) {
            IrToMachineCode.Span span = mc.lookupByIrId(id);
            if (span != null) {
                results.add(new IrToMachineCode.Entry(id, span.mcOffset(), span.mcLength()));
            }
        }
        if (results.isEmpty()) {
            return null;
        }
        return List.copyOf(results);
    }

    public SourcePosition mcToSource(int mcOffset) {
        Validators.validateSpanValue(mcOffset);
        IrToMachineCode mc = irToMachineCode;
        if (mc == null) {
            return null;
        }

        Integer currentId = mc.lookupByMcOffset(mcOffset);
        if (currentId == null) {
            return null;
        }

        for (int i = irToIr.size() - 1; i >= 0; i--) {
            currentId = irToIr.get(i).lookupByNewId(currentId);
            if (currentId == null) {
                return null;
            }
        }

        Integer astNodeId = astToIr.lookupByIrId(currentId);
        if (astNodeId == null) {
            return null;
        }

        return sourceToAst.lookupByNodeId(astNodeId);
    }
}
