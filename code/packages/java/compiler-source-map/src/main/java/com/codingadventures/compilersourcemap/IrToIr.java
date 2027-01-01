package com.codingadventures.compilersourcemap;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/** Tracks IR-to-IR mappings and idempotent deletions for one optimizer pass. */
public final class IrToIr {
    public record Entry(int originalId, List<Integer> newIds) {}

    private final String passName;
    private final int maxEntries;
    private final int maxIdsPerEntry;
    private final List<Entry> entries = new ArrayList<>();
    private final Set<Integer> deleted = new HashSet<>();
    private final Set<Integer> mappedOriginals = new HashSet<>();

    public IrToIr(String passName) {
        this(passName, Constants.MAX_ENTRIES_PER_SEGMENT, Constants.MAX_IR_IDS_PER_ENTRY);
    }

    public IrToIr(String passName, int maxEntries, int maxIdsPerEntry) {
        if (!Validators.isValidUtf16Text(passName, Constants.MAX_PASS_NAME_LENGTH)) {
            throw new CompilerSourceMapException.InvalidPassNameException();
        }
        this.passName = passName;
        this.maxEntries = maxEntries;
        this.maxIdsPerEntry = maxIdsPerEntry;
    }

    public String passName() {
        return passName;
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

    public Set<Integer> deleted() {
        return Set.copyOf(deleted);
    }

    public boolean isDeleted(int originalId) {
        return deleted.contains(originalId);
    }

    public void addMapping(int originalId, List<Integer> newIds) {
        Validators.validateIdentifier(originalId);
        if (deleted.contains(originalId)) {
            throw new CompilerSourceMapException.ConflictingMappingException();
        }
        List<Integer> immutableNewIds = Validators.copyAndValidateIds(newIds, maxIdsPerEntry);
        if (entries.size() >= maxEntries) {
            throw new CompilerSourceMapException.BudgetExceededException();
        }
        mappedOriginals.add(originalId);
        entries.add(new Entry(originalId, immutableNewIds));
    }

    public void addDeletion(int originalId) {
        Validators.validateIdentifier(originalId);
        if (mappedOriginals.contains(originalId)) {
            throw new CompilerSourceMapException.ConflictingMappingException();
        }
        if (deleted.contains(originalId)) {
            return;
        }
        if (entries.size() >= maxEntries) {
            throw new CompilerSourceMapException.BudgetExceededException();
        }
        deleted.add(originalId);
        entries.add(new Entry(originalId, List.of()));
    }

    public List<Integer> lookupByOriginalId(int originalId) {
        Validators.validateIdentifier(originalId);
        if (deleted.contains(originalId)) {
            return null;
        }
        for (Entry entry : entries) {
            if (entry.originalId() == originalId) {
                return List.copyOf(entry.newIds());
            }
        }
        return null;
    }

    public Integer lookupByNewId(int newId) {
        Validators.validateIdentifier(newId);
        for (Entry entry : entries) {
            if (deleted.contains(entry.originalId())) {
                continue;
            }
            if (entry.newIds().contains(newId)) {
                return entry.originalId();
            }
        }
        return null;
    }
}
