/// Pretty-printer for `symbolic_ir` expressions in multiple CAS
/// dialects (Macsyma, Maple, Mathematica, Lisp) plus 2D box layout.
library;

export 'src/box_layout.dart' show Align, LayoutBox, atom, hbox, pretty2d, vbox;
export 'src/dialect.dart'
    show
        Dialect,
        defaultBinaryOp,
        defaultFunctionName,
        defaultPrecedence,
        defaultUnaryOp,
        precAdd,
        precAnd,
        precAtom,
        precCall,
        precCmp,
        precMul,
        precNeg,
        precNot,
        precOr,
        precPow;
export 'src/lisp.dart' show LispDialect, formatLisp;
export 'src/macsyma.dart' show MacsymaDialect, macsymaSugar;
export 'src/maple.dart' show MapleDialect;
export 'src/mathematica.dart' show MathematicaDialect;
export 'src/walker.dart'
    show
        HeadFormatterFn,
        pretty,
        registerHeadFormatter,
        unregisterHeadFormatter;
