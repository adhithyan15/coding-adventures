/// Backend-agnostic JavaScript AST (ESTree wire format). The Dart
/// lane of `javascript-ast`: the AST the JavaScript frontend emits
/// and every downstream consumer reads.
library;

export 'src/declaration.dart';
export 'src/disposal.dart';
export 'src/expression.dart'
    hide
        asObject,
        describeJson,
        nestDepth,
        optCv,
        optExpr,
        reqBool,
        reqDouble,
        reqExpr,
        reqExprList,
        reqField,
        reqString;
export 'src/program.dart';
export 'src/statement.dart';
