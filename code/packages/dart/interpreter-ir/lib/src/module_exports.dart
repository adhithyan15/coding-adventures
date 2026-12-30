/// `IIRExport` and `IIRImport` — module system declarations.
///
/// The Dart lane of the reference `module_exports` module.
library;

// ---------------------------------------------------------------------------
// IIRExport
// ---------------------------------------------------------------------------

/// A function that a module makes visible to other modules.
class IIRExport {
  /// Create a new export with no alias.
  IIRExport(this.functionName) : alias = null;

  IIRExport._(this.functionName, this.alias);

  /// The name of the function as it appears in the module.
  final String functionName;

  /// Optional public-facing alias.
  final String? alias;

  /// Builder: publish the function under a different name.
  IIRExport withAlias(String alias) => IIRExport._(functionName, alias);

  /// The name that external modules use to refer to this function.
  String publicName() => alias ?? functionName;

  @override
  bool operator ==(Object other) =>
      other is IIRExport &&
      other.functionName == functionName &&
      other.alias == alias;

  @override
  int get hashCode => Object.hash(functionName, alias);

  @override
  String toString() => 'IIRExport(function_name: $functionName, alias: $alias)';
}

// ---------------------------------------------------------------------------
// IIRImport
// ---------------------------------------------------------------------------

/// A function that a module requires from another module.
class IIRImport {
  /// Create a new import with no type annotations.
  IIRImport(this.moduleName, this.functionName, this.returnType)
    : localAlias = null,
      paramTypes = [];

  IIRImport._(
    this.moduleName,
    this.functionName,
    this.localAlias,
    this.paramTypes,
    this.returnType,
  );

  /// The module that provides this function.
  final String moduleName;

  /// The function name as published by the exporting module.
  final String functionName;

  /// The name used inside *this* module's call instructions.
  final String? localAlias;

  /// Expected parameter types for type-checking during linking.
  final List<String> paramTypes;

  /// Expected return type of the imported function.
  final String returnType;

  /// Builder: set the local alias used by call instructions.
  IIRImport withLocalAlias(String alias) =>
      IIRImport._(moduleName, functionName, alias, paramTypes, returnType);

  /// Builder: set the expected parameter types.
  IIRImport withParams(List<String> params) => IIRImport._(
    moduleName,
    functionName,
    localAlias,
    List<String>.of(params),
    returnType,
  );

  /// The name that call instructions inside this module use.
  String localName() => localAlias ?? functionName;

  @override
  bool operator ==(Object other) =>
      other is IIRImport &&
      other.moduleName == moduleName &&
      other.functionName == functionName &&
      other.localAlias == localAlias &&
      _stringListsEqual(other.paramTypes, paramTypes) &&
      other.returnType == returnType;

  @override
  int get hashCode => Object.hash(
    moduleName,
    functionName,
    localAlias,
    Object.hashAll(paramTypes),
    returnType,
  );

  @override
  String toString() =>
      'IIRImport(module_name: $moduleName, function_name: $functionName, '
      'local_alias: $localAlias, param_types: $paramTypes, '
      'return_type: $returnType)';
}

bool _stringListsEqual(List<String> a, List<String> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}
