package com.codingadventures.compilersourcemap;

import java.util.ArrayList;
import java.util.List;

/** Maps source positions to AST node identifiers. */
public final class SourceToAst {
    public record Entry(SourcePosition pos, int astNodeId) {}

    private final int maxEntries;
    private final List<Entry> entries = new ArrayList<>();

    public SourceToAst() {
        this(Constants.MAX_ENTRIES_PER_SEGMENT);
    }

    public SourceToAst(int maxEntries) {
        this.maxEntries = maxEntries;
    }

    public int maxEntries() {
        return maxEntries;
    }

    public List<Entry> entries() {
        return List.copyOf(entries);
    }

    public void add(SourcePosition pos, int astNodeId) {
        if (pos == null) {
            throw new CompilerSourceMapException.InvalidPositionException();
        }
        Validators.validateIdentifier(astNodeId);
        if (entries.size() >= maxEntries) {
            throw new CompilerSourceMapException.BudgetExceededException();
        }
        entries.add(new Entry(pos, astNodeId));
    }

    public SourcePosition lookupByNodeId(int astNodeId) {
        Validators.validateIdentifier(astNodeId);
        for (Entry entry : entries) {
            if (entry.astNodeId() == astNodeId) {
                return entry.pos();
            }
        }
        return null;
    }
}
