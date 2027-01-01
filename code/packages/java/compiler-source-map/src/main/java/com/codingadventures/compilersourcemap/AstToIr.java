package com.codingadventures.compilersourcemap;

import java.util.ArrayList;
import java.util.List;

/** Maps AST node identifiers to IR instruction identifiers. */
public final class AstToIr {
    public record Entry(int astNodeId, List<Integer> irIds) {}

    private final int maxEntries;
    private final int maxIdsPerEntry;
    private final List<Entry> entries = new ArrayList<>();

    public AstToIr() {
        this(Constants.MAX_ENTRIES_PER_SEGMENT, Constants.MAX_IR_IDS_PER_ENTRY);
    }

    public AstToIr(int maxEntries, int maxIdsPerEntry) {
        this.maxEntries = maxEntries;
        this.maxIdsPerEntry = maxIdsPerEntry;
    }

    public int maxEntries() {
        return maxEntries;
    }

    public int maxIdsPerEntry() {
        return maxIdsPerEntry;
    }

    public List<Entry> entries() {
        return List.copyOf(entries);
    }

    public void add(int astNodeId, List<Integer> irIds) {
        Validators.validateIdentifier(astNodeId);
        List<Integer> immutableIds = Validators.copyAndValidateIds(irIds, maxIdsPerEntry);
        if (entries.size() >= maxEntries) {
            throw new CompilerSourceMapException.BudgetExceededException();
        }
        entries.add(new Entry(astNodeId, immutableIds));
    }

    public List<Integer> lookupByAstNodeId(int astNodeId) {
        Validators.validateIdentifier(astNodeId);
        for (Entry entry : entries) {
            if (entry.astNodeId() == astNodeId) {
                return List.copyOf(entry.irIds());
            }
        }
        return null;
    }

    public Integer lookupByIrId(int irId) {
        Validators.validateIdentifier(irId);
        for (Entry entry : entries) {
            if (entry.irIds().contains(irId)) {
                return entry.astNodeId();
            }
        }
        return null;
    }
}
