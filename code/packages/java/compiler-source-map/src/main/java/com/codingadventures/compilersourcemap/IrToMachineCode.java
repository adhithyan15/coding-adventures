package com.codingadventures.compilersourcemap;

import java.util.ArrayList;
import java.util.List;

/** Maps final IR instruction identifiers to overflow-safe machine-code spans. */
public final class IrToMachineCode {
    public record Span(int mcOffset, int mcLength) {}

    public record Entry(int irId, int mcOffset, int mcLength) {}

    private final int maxEntries;
    private final List<Entry> entries = new ArrayList<>();

    public IrToMachineCode() {
        this(Constants.MAX_ENTRIES_PER_SEGMENT);
    }

    public IrToMachineCode(int maxEntries) {
        this.maxEntries = maxEntries;
    }

    public int maxEntries() {
        return maxEntries;
    }

    public List<Entry> entries() {
        return List.copyOf(entries);
    }

    public void add(int irId, int mcOffset, int mcLength) {
        Validators.validateIdentifier(irId);
        Validators.validateSpanRange(mcOffset, mcLength);
        if (entries.size() >= maxEntries) {
            throw new CompilerSourceMapException.BudgetExceededException();
        }
        entries.add(new Entry(irId, mcOffset, mcLength));
    }

    public Span lookupByIrId(int irId) {
        Validators.validateIdentifier(irId);
        for (Entry entry : entries) {
            if (entry.irId() == irId) {
                return new Span(entry.mcOffset(), entry.mcLength());
            }
        }
        return null;
    }

    public Integer lookupByMcOffset(int offset) {
        Validators.validateSpanValue(offset);
        for (Entry entry : entries) {
            if (entry.mcLength() > Constants.MIN_NON_NEGATIVE
                    && offset >= entry.mcOffset()
                    && offset - entry.mcOffset() < entry.mcLength()) {
                return entry.irId();
            }
        }
        return null;
    }
}
