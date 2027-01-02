import 'constants.dart';
import 'errors.dart';
import 'models.dart';

List<int> _copyAndValidateIds(List<int> ids, int maxIdsPerEntry) {
  if (ids.length > maxIdsPerEntry) {
    throw const CompilerSourceMapException.budgetExceeded();
  }
  final copied = <int>[];
  for (final id in ids) {
    validateIdentifier(id);
    copied.add(id);
  }
  return List<int>.unmodifiable(copied);
}

final class SourceToAst {
  SourceToAst({this.maxEntries = maxEntriesPerSegment});

  final int maxEntries;
  final List<SourceToAstEntry> _entries = <SourceToAstEntry>[];

  List<SourceToAstEntry> get entries =>
      List<SourceToAstEntry>.unmodifiable(_entries);

  void add(SourcePosition pos, int astNodeId) {
    validateIdentifier(astNodeId);
    if (_entries.length >= maxEntries) {
      throw const CompilerSourceMapException.budgetExceeded();
    }
    _entries.add(SourceToAstEntry(pos: pos, astNodeId: astNodeId));
  }

  SourcePosition? lookupByNodeId(int astNodeId) {
    validateIdentifier(astNodeId);
    for (final entry in _entries) {
      if (entry.astNodeId == astNodeId) return entry.pos;
    }
    return null;
  }
}

final class AstToIr {
  AstToIr({
    this.maxEntries = maxEntriesPerSegment,
    this.maxIdsPerEntry = maxIrIdsPerEntry,
  });

  final int maxEntries;
  final int maxIdsPerEntry;
  final List<AstToIrEntry> _entries = <AstToIrEntry>[];

  List<AstToIrEntry> get entries => List<AstToIrEntry>.unmodifiable(_entries);

  void add(int astNodeId, List<int> irIds) {
    validateIdentifier(astNodeId);
    final immutableIds = _copyAndValidateIds(irIds, maxIdsPerEntry);
    if (_entries.length >= maxEntries) {
      throw const CompilerSourceMapException.budgetExceeded();
    }
    _entries.add(AstToIrEntry(astNodeId: astNodeId, irIds: immutableIds));
  }

  List<int>? lookupByAstNodeId(int astNodeId) {
    validateIdentifier(astNodeId);
    for (final entry in _entries) {
      if (entry.astNodeId == astNodeId) {
        return List<int>.unmodifiable(entry.irIds);
      }
    }
    return null;
  }

  int? lookupByIrId(int irId) {
    validateIdentifier(irId);
    for (final entry in _entries) {
      if (entry.irIds.contains(irId)) return entry.astNodeId;
    }
    return null;
  }
}

final class IrToIr {
  factory IrToIr(
    String passName, {
    int maxEntries = maxEntriesPerSegment,
    int maxIdsPerEntry = maxIrIdsPerEntry,
  }) {
    if (!isValidUtf16Text(passName, maxPassNameLength)) {
      throw const CompilerSourceMapException.invalidPassName();
    }
    return IrToIr._(passName, maxEntries, maxIdsPerEntry);
  }

  IrToIr._(this.passName, this.maxEntries, this.maxIdsPerEntry);

  final String passName;
  final int maxEntries;
  final int maxIdsPerEntry;
  final List<IrToIrEntry> _entries = <IrToIrEntry>[];
  final Set<int> _deleted = <int>{};
  final Set<int> _mappedOriginals = <int>{};

  List<IrToIrEntry> get entries => List<IrToIrEntry>.unmodifiable(_entries);

  Set<int> get deleted => Set<int>.unmodifiable(_deleted);

  bool isDeleted(int originalId) => _deleted.contains(originalId);

  void addMapping(int originalId, List<int> newIds) {
    validateIdentifier(originalId);
    if (_deleted.contains(originalId)) {
      throw const CompilerSourceMapException.conflictingMapping();
    }
    final immutableNewIds = _copyAndValidateIds(newIds, maxIdsPerEntry);
    if (_entries.length >= maxEntries) {
      throw const CompilerSourceMapException.budgetExceeded();
    }
    _mappedOriginals.add(originalId);
    _entries.add(IrToIrEntry(originalId: originalId, newIds: immutableNewIds));
  }

  void addDeletion(int originalId) {
    validateIdentifier(originalId);
    if (_mappedOriginals.contains(originalId)) {
      throw const CompilerSourceMapException.conflictingMapping();
    }
    if (_deleted.contains(originalId)) return;
    if (_entries.length >= maxEntries) {
      throw const CompilerSourceMapException.budgetExceeded();
    }
    _deleted.add(originalId);
    _entries.add(IrToIrEntry(originalId: originalId, newIds: const <int>[]));
  }

  List<int>? lookupByOriginalId(int originalId) {
    validateIdentifier(originalId);
    if (_deleted.contains(originalId)) return null;
    for (final entry in _entries) {
      if (entry.originalId == originalId) {
        return List<int>.unmodifiable(entry.newIds);
      }
    }
    return null;
  }

  int? lookupByNewId(int newId) {
    validateIdentifier(newId);
    for (final entry in _entries) {
      if (_deleted.contains(entry.originalId)) continue;
      if (entry.newIds.contains(newId)) return entry.originalId;
    }
    return null;
  }
}

final class IrToMachineCode {
  IrToMachineCode({this.maxEntries = maxEntriesPerSegment});

  final int maxEntries;
  final List<IrToMachineCodeEntry> _entries = <IrToMachineCodeEntry>[];

  List<IrToMachineCodeEntry> get entries =>
      List<IrToMachineCodeEntry>.unmodifiable(_entries);

  void add(int irId, int mcOffset, int mcLength) {
    validateIdentifier(irId);
    validateSpanRange(mcOffset, mcLength);
    if (_entries.length >= maxEntries) {
      throw const CompilerSourceMapException.budgetExceeded();
    }
    _entries.add(
      IrToMachineCodeEntry(
        irId: irId,
        mcOffset: mcOffset,
        mcLength: mcLength,
      ),
    );
  }

  IrToMachineCodeSpan? lookupByIrId(int irId) {
    validateIdentifier(irId);
    for (final entry in _entries) {
      if (entry.irId == irId) {
        return IrToMachineCodeSpan(
          mcOffset: entry.mcOffset,
          mcLength: entry.mcLength,
        );
      }
    }
    return null;
  }

  int? lookupByMcOffset(int offset) {
    validateSpanValue(offset);
    for (final entry in _entries) {
      if (entry.mcLength > minNonNegative &&
          offset >= entry.mcOffset &&
          offset < entry.mcOffset + entry.mcLength) {
        return entry.irId;
      }
    }
    return null;
  }
}
