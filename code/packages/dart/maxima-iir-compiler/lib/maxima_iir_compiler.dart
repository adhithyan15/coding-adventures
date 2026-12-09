/// Maxima source → `IIRModule`, **v0.1.0** — the next item in the
/// Wave 5 rollout, right after `macsyma-iir-compiler` itself.
///
/// Maxima and Macsyma share the *exact same* algebraic surface (a
/// program written for one runs on the other), so this lane is a
/// direct re-export of the macsyma lane's public API with no shim
/// function — exactly like the reference.
///
/// There is no `maxima-vm`: `macsyma_vm`'s `run` executes any
/// `IIRModule` regardless of the module's `language` field.
library;

export 'package:coding_adventures_macsyma_iir_compiler/macsyma_iir_compiler.dart'
    show compile, compileSource, MacsymaIirError;
