import 'constants.dart';
import 'errors.dart';
import 'models.dart';
import 'segments.dart';

final class SourceMapChain {
  SourceMapChain({
    SourceToAst? sourceToAst,
    AstToIr? astToIr,
    this.irToMachineCode,
    this.maxPasses = maxOptimizerPasses,
    this.maxFanOut = maxCompositeFanOut,
  })  : sourceToAst = sourceToAst ?? SourceToAst(),
        astToIr = astToIr ?? AstToIr();

  final SourceToAst sourceToAst;
  final AstToIr astToIr;
  final int maxPasses;
  final int maxFanOut;
  final List<IrToIr> _irToIr = <IrToIr>[];
  IrToMachineCode? irToMachineCode;

  List<IrToIr> get irToIr => List<IrToIr>.unmodifiable(_irToIr);

  void addOptimizerPass(IrToIr segment) {
    if (_irToIr.length >= maxPasses) {
      throw const CompilerSourceMapException.budgetExceeded();
    }
    _irToIr.add(segment);
  }

  List<IrToMachineCodeEntry>? sourceToMc(SourcePosition pos) {
    final mc = irToMachineCode;
    if (mc == null) return null;

    int? astNodeId;
    for (final entry in sourceToAst.entries) {
      if (entry.pos.file == pos.file &&
          entry.pos.line == pos.line &&
          entry.pos.column == pos.column) {
        astNodeId = entry.astNodeId;
        break;
      }
    }
    if (astNodeId == null) return null;

    final initialIrIds = astToIr.lookupByAstNodeId(astNodeId);
    if (initialIrIds == null || initialIrIds.isEmpty) return null;

    var currentIds = List<int>.from(initialIrIds);
    for (final pass in _irToIr) {
      final nextIds = <int>[];
      for (final id in currentIds) {
        if (pass.isDeleted(id)) continue;
        final mapped = pass.lookupByOriginalId(id);
        if (mapped != null) {
          if (nextIds.length + mapped.length > maxFanOut) {
            throw const CompilerSourceMapException.budgetExceeded();
          }
          nextIds.addAll(mapped);
        }
      }
      currentIds = nextIds;
      if (currentIds.isEmpty) return null;
    }

    final results = <IrToMachineCodeEntry>[];
    for (final id in currentIds) {
      final span = mc.lookupByIrId(id);
      if (span != null) {
        results.add(
          IrToMachineCodeEntry(
            irId: id,
            mcOffset: span.mcOffset,
            mcLength: span.mcLength,
          ),
        );
      }
    }
    if (results.isEmpty) return null;
    return List<IrToMachineCodeEntry>.unmodifiable(results);
  }

  SourcePosition? mcToSource(int mcOffset) {
    validateSpanValue(mcOffset);
    final mc = irToMachineCode;
    if (mc == null) return null;

    var currentId = mc.lookupByMcOffset(mcOffset);
    if (currentId == null) return null;

    for (var i = _irToIr.length - 1; i >= 0; i -= 1) {
      currentId = _irToIr[i].lookupByNewId(currentId!);
      if (currentId == null) return null;
    }

    final astNodeId = astToIr.lookupByIrId(currentId!);
    if (astNodeId == null) return null;

    return sourceToAst.lookupByNodeId(astNodeId);
  }
}
