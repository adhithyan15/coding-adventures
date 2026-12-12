// net_analysis.go resolves network operations with go/types using only a
// validated, caller-supplied export bundle. Any import or receiver that cannot
// be proven remains a coarse net:*:* finding instead of being treated as pure.
package main

import (
	"fmt"
	"go/ast"
	"go/constant"
	"go/token"
	"go/types"
	"net"
	"sort"
	"strconv"
	"strings"
)

type typedFileSet struct {
	production map[string]*types.Info
	tests      map[string]*types.Info
}

type netTypedContext struct {
	name     string
	files    map[string]*ast.File
	infos    map[string]*types.Info
	owners   map[string]string
	complete bool
}

func typeCheckNetScopes(prod, tests *sourceScope, bundle *typeExportBundle, module string) (map[string]*types.Info, map[string]*types.Info, []string, []string, []netTypedContext) {
	prodInfo := make(map[string]*types.Info)
	testInfo := make(map[string]*types.Info)
	var prodErrors, testErrors []string
	var internalErrors, externalErrors []string
	var contexts []netTypedContext
	baseImporter := bundle.importer(prod.fset)
	prodFiles := sortedASTFiles(prod.files)
	if len(prodFiles) == 0 {
		prodErrors = append(prodErrors, "net type resolution failed: package has no production Go files")
		return prodInfo, testInfo, prodErrors, testErrors, contexts
	}
	prodName := prodFiles[0].Name.Name
	prodInfoAll := newTypesInfo()
	prodCfg := types.Config{Importer: baseImporter, Sizes: sizesFor(bundle), GoVersion: bundle.Manifest.Context.LanguageVersion, Error: func(err error) { prodErrors = append(prodErrors, err.Error()) }}
	prodPkg, err := prodCfg.Check(module, prod.fset, prodFiles, prodInfoAll)
	if err != nil && len(prodErrors) == 0 {
		prodErrors = append(prodErrors, err.Error())
	}
	if prodPkg != nil {
		context := netTypedContext{name: "production", files: make(map[string]*ast.File), infos: make(map[string]*types.Info), owners: make(map[string]string), complete: err == nil && len(prodErrors) == 0}
		for name, file := range prod.files {
			if file.Name.Name == prodName {
				prodInfo[name] = prodInfoAll
				context.files[name], context.infos[name], context.owners[name] = file, prodInfoAll, "production"
			}
		}
		contexts = append(contexts, context)
	}

	internalFiles := make([]*ast.File, 0)
	externalFiles := make([]*ast.File, 0)
	for _, file := range sortedASTFiles(tests.files) {
		if file.Name.Name == prodName {
			internalFiles = append(internalFiles, file)
		} else {
			externalFiles = append(externalFiles, file)
		}
	}
	if len(internalFiles) > 0 {
		combined := append(append([]*ast.File(nil), prodFiles...), internalFiles...)
		info := newTypesInfo()
		cfg := types.Config{Importer: baseImporter, Sizes: sizesFor(bundle), GoVersion: bundle.Manifest.Context.LanguageVersion, Error: func(err error) { internalErrors = append(internalErrors, err.Error()) }}
		if _, checkErr := cfg.Check(module+"#internal-tests", prod.fset, combined, info); checkErr != nil && len(internalErrors) == 0 {
			internalErrors = append(internalErrors, checkErr.Error())
		}
		context := netTypedContext{name: "internal-tests", files: make(map[string]*ast.File), infos: make(map[string]*types.Info), owners: make(map[string]string), complete: len(internalErrors) == 0 && len(prodErrors) == 0}
		for name, file := range prod.files {
			if file.Name.Name == prodName {
				context.files[name], context.infos[name], context.owners[name] = file, info, "production"
				testInfo[name] = info
			}
		}
		for name := range tests.files {
			if tests.files[name].Name.Name == prodName {
				testInfo[name] = info
				context.files[name], context.infos[name], context.owners[name] = tests.files[name], info, "tests"
			}
		}
		contexts = append(contexts, context)
	}
	if len(externalFiles) > 0 {
		if prodPkg == nil || module == "" {
			externalErrors = append(externalErrors, "external test package cannot bind to the production module")
		} else {
			info := newTypesInfo()
			cfg := types.Config{
				Importer:  moduleImporter{module: module, packageValue: exportedPackageView(prodPkg), fallback: baseImporter},
				Sizes:     sizesFor(bundle),
				GoVersion: bundle.Manifest.Context.LanguageVersion,
				Error:     func(err error) { externalErrors = append(externalErrors, err.Error()) },
			}
			if _, checkErr := cfg.Check(module+"_test", prod.fset, externalFiles, info); checkErr != nil && len(externalErrors) == 0 {
				externalErrors = append(externalErrors, checkErr.Error())
			}
			context := netTypedContext{name: "external-tests", files: make(map[string]*ast.File), infos: make(map[string]*types.Info), owners: make(map[string]string), complete: len(externalErrors) == 0 && len(prodErrors) == 0}
			for name := range tests.files {
				if tests.files[name].Name.Name != prodName {
					testInfo[name] = info
					context.files[name], context.infos[name], context.owners[name] = tests.files[name], info, "tests"
				}
			}
			contexts = append(contexts, context)
		}
	}
	if len(prodErrors) > 0 && (hasNetImport(tests.files) || len(internalFiles)+len(externalFiles) > 0) {
		message := "production type resolution failed; test package cannot be checked"
		if len(internalFiles) > 0 {
			internalErrors = append(internalErrors, message)
		}
		if len(externalFiles) > 0 {
			externalErrors = append(externalErrors, message)
		}
	}
	for index := range contexts {
		switch contexts[index].name {
		case "production":
			contexts[index].complete = contexts[index].complete && len(prodErrors) == 0
		case "internal-tests":
			contexts[index].complete = contexts[index].complete && len(internalErrors) == 0 && len(prodErrors) == 0
		case "external-tests":
			contexts[index].complete = contexts[index].complete && len(externalErrors) == 0 && len(prodErrors) == 0
		}
	}
	testErrors = append(testErrors, internalErrors...)
	testErrors = append(testErrors, externalErrors...)
	sort.Strings(prodErrors)
	sort.Strings(testErrors)
	return prodInfo, testInfo, prodErrors, testErrors, contexts
}

type moduleImporter struct {
	module       string
	packageValue *types.Package
	fallback     types.Importer
}

func (i moduleImporter) Import(path string) (*types.Package, error) {
	if path == i.module {
		return i.packageValue, nil
	}
	return i.fallback.Import(path)
}

func exportedPackageView(source *types.Package) *types.Package {
	view := types.NewPackage(source.Path(), source.Name())
	for _, name := range source.Scope().Names() {
		object := source.Scope().Lookup(name)
		if object.Exported() {
			view.Scope().Insert(object)
		}
	}
	view.MarkComplete()
	return view
}

func newTypesInfo() *types.Info {
	return &types.Info{
		Types:      make(map[ast.Expr]types.TypeAndValue),
		Defs:       make(map[*ast.Ident]types.Object),
		Uses:       make(map[*ast.Ident]types.Object),
		Selections: make(map[*ast.SelectorExpr]*types.Selection),
		Implicits:  make(map[ast.Node]types.Object),
	}
}

func sortedASTFiles(files map[string]*ast.File) []*ast.File {
	names := make([]string, 0, len(files))
	for name := range files {
		names = append(names, name)
	}
	sort.Strings(names)
	out := make([]*ast.File, 0, len(names))
	for _, name := range names {
		out = append(out, files[name])
	}
	return out
}

func hasNetImport(files map[string]*ast.File) bool {
	for _, file := range files {
		for _, spec := range file.Imports {
			if spec.Path != nil && unquoteImportPath(spec.Path.Value) == "net" {
				return true
			}
		}
	}
	return false
}

func removeLegacyNetImportFindings(found []DetectedCapability) []DetectedCapability {
	out := found[:0]
	for _, item := range found {
		if item.Capability == "net:*:*" && item.Evidence == `import "net"` {
			continue
		}
		out = append(out, item)
	}
	return out
}

func coarseNetFinding(fset *token.FileSet, files map[string]*ast.File) []DetectedCapability {
	var out []DetectedCapability
	for name, file := range files {
		if isGeneratedCapabilityFile(name) {
			continue
		}
		local, dotImport, imported := netImportBinding(file)
		typeSelectors := netTypeSelectors(file)
		typeIdentifiers := dotImportedTypeIdentifiers(file)
		used := false
		ast.Inspect(file, func(node ast.Node) bool {
			switch value := node.(type) {
			case *ast.CallExpr:
				if selector, ok := value.Fun.(*ast.SelectorExpr); ok {
					if imported && local != "_" {
						if receiver, ok := selector.X.(*ast.Ident); ok && receiver.Name == local {
							if !pureNetFunction(selector.Sel.Name) && !pureNetMethod(selector.Sel.Name) {
								used = true
							}
						} else if mayHaveNetEffect(selector.Sel.Name) {
							used = true
						}
					} else if mayHaveNetEffect(selector.Sel.Name) {
						used = true
					}
				} else if ident, ok := value.Fun.(*ast.Ident); ok && imported && dotImport {
					if ident.Obj == nil && token.IsExported(ident.Name) && !pureNetFunction(ident.Name) && !netTypeName(ident.Name) && !typeIdentifiers[ident] {
						used = true
					}
				}
			case *ast.SelectorExpr:
				if imported && local != "_" {
					if receiver, ok := value.X.(*ast.Ident); ok && receiver.Name == local {
						if !typeSelectors[value] && !pureNetFunction(value.Sel.Name) && !pureNetMethod(value.Sel.Name) {
							used = true
						}
					} else if mayHaveNetEffect(value.Sel.Name) {
						used = true
					}
				} else if mayHaveNetEffect(value.Sel.Name) {
					used = true
				}
			case *ast.Ident:
				if imported && dotImport && value.Obj == nil && token.IsExported(value.Name) && !pureNetFunction(value.Name) && !netTypeName(value.Name) && !typeIdentifiers[value] {
					used = true
				}
			}
			return true
		})
		if used {
			line := 1
			for _, spec := range file.Imports {
				if unquoteImportPath(spec.Path.Value) == "net" {
					line = fset.Position(spec.Pos()).Line
					break
				}
			}
			anchor := token.Pos(0)
			for _, spec := range file.Imports {
				if unquoteImportPath(spec.Path.Value) == "net" {
					anchor = spec.Pos()
					break
				}
			}
			out = append(out, DetectedCapability{File: name, Line: line, Capability: "net:*:*", Evidence: "unresolved net operation requires offline type exports", source: physicalSourcePosition(name, fset, anchor)})
		}
	}
	return out
}

func netTypeSelectors(file *ast.File) map[*ast.SelectorExpr]bool {
	result := make(map[*ast.SelectorExpr]bool)
	var mark func(ast.Expr)
	mark = func(expr ast.Expr) {
		if expr == nil {
			return
		}
		switch value := expr.(type) {
		case *ast.SelectorExpr:
			result[value] = true
			mark(value.X)
		case *ast.StarExpr:
			mark(value.X)
		case *ast.ArrayType:
			mark(value.Len)
			mark(value.Elt)
		case *ast.MapType:
			mark(value.Key)
			mark(value.Value)
		case *ast.ChanType:
			mark(value.Value)
		case *ast.FuncType:
			markFieldList(value.Params, mark)
			markFieldList(value.Results, mark)
		case *ast.InterfaceType:
			markFieldList(value.Methods, mark)
		case *ast.StructType:
			markFieldList(value.Fields, mark)
		case *ast.Ellipsis:
			mark(value.Elt)
		case *ast.IndexExpr:
			mark(value.X)
			mark(value.Index)
		case *ast.IndexListExpr:
			mark(value.X)
			for _, index := range value.Indices {
				mark(index)
			}
		case *ast.ParenExpr:
			mark(value.X)
		}
	}
	ast.Inspect(file, func(node ast.Node) bool {
		switch value := node.(type) {
		case *ast.TypeSpec:
			mark(value.Type)
		case *ast.Field:
			mark(value.Type)
		case *ast.ValueSpec:
			mark(value.Type)
		case *ast.TypeAssertExpr:
			mark(value.Type)
		case *ast.CompositeLit:
			mark(value.Type)
		case *ast.FuncType:
			mark(value)
		}
		return true
	})
	return result
}

func markFieldList(fields *ast.FieldList, mark func(ast.Expr)) {
	if fields == nil {
		return
	}
	for _, field := range fields.List {
		mark(field.Type)
	}
}

func netImportBinding(file *ast.File) (local string, dot bool, found bool) {
	for _, spec := range file.Imports {
		if spec.Path == nil || unquoteImportPath(spec.Path.Value) != "net" {
			continue
		}
		if spec.Name == nil {
			return "net", false, true
		}
		if spec.Name.Name == "." {
			return ".", true, true
		}
		return spec.Name.Name, false, true
	}
	return "", false, false
}

func unquoteImportPath(value string) string {
	path, err := strconv.Unquote(value)
	if err != nil {
		return strings.Trim(value, "\"`")
	}
	return path
}

func pureNetFunction(name string) bool {
	switch name {
	case "JoinHostPort", "SplitHostPort", "ParseIP", "ParseCIDR", "ParseMAC", "CIDRMask", "IPv4", "IPv6loopback", "IPv4len", "IPv6len", "IPv4zero", "IPv4bcast", "IPv4allsys", "IPv4allrouter", "IPv6zero", "IPv6unspecified", "IPv6interfacelocalallnodes", "IPv6linklocalallnodesrouters", "ErrClosed", "ErrWriteToConnected", "ErrWriteToUnconnected", "ErrMissingAddress", "DefaultResolver":
		return true
	default:
		return false
	}
}

func netTypeName(name string) bool {
	switch name {
	case "Addr", "AddrError", "Buffers", "Conn", "DNSConfigError", "DNSError", "Dialer", "Error", "Flags", "HardwareAddr", "IP", "IPAddr", "IPConn", "IPMask", "IPNet", "Interface", "InvalidAddrError", "KeepAliveConfig", "Listener", "ListenConfig", "MX", "NS", "OpError", "PacketConn", "ParseError", "Resolver", "SRV", "TCPAddr", "TCPConn", "TCPListener", "UDPAddr", "UDPConn", "UDPListener", "UnixAddr", "UnixConn", "UnixListener", "UnknownNetworkError":
		return true
	default:
		return false
	}
}

func dotImportedTypeIdentifiers(file *ast.File) map[*ast.Ident]bool {
	result := make(map[*ast.Ident]bool)
	mark := func(expr ast.Expr) {
		if expr == nil {
			return
		}
		ast.Inspect(expr, func(node ast.Node) bool {
			if ident, ok := node.(*ast.Ident); ok {
				result[ident] = true
			}
			return true
		})
	}
	ast.Inspect(file, func(node ast.Node) bool {
		switch value := node.(type) {
		case *ast.TypeSpec:
			mark(value.Type)
		case *ast.ValueSpec:
			mark(value.Type)
		case *ast.Field:
			mark(value.Type)
		case *ast.CompositeLit:
			mark(value.Type)
		case *ast.TypeAssertExpr:
			mark(value.Type)
		}
		return true
	})
	return result
}

func pureNetMethod(name string) bool {
	switch name {
	case "String", "Error", "Timeout", "Temporary", "Equal", "IsUnspecified", "IsLoopback", "IsPrivate", "IsInterfaceLocalMulticast", "IsLinkLocalMulticast", "IsLinkLocalUnicast", "IsMulticast", "IsGlobalUnicast", "IsValid", "Is4", "Is4In6", "Is6", "To4", "To16", "AppendText", "MarshalText", "UnmarshalText", "DefaultMask", "Mask", "Network", "Contains", "Size", "Count", "HardwareAddr":
		return true
	default:
		return false
	}
}

func netOperationMethodName(name string) bool {
	switch name {
	case "Dial", "DialTimeout", "DialContext", "Listen", "ListenPacket", "Accept", "LookupHost", "LookupAddr", "LookupCNAME", "LookupIP", "LookupNetIP", "LookupMX", "LookupNS", "LookupSRV", "LookupTXT", "LookupPort", "Interfaces", "InterfaceAddrs", "InterfaceByIndex", "InterfaceByName":
		return true
	default:
		return false
	}
}

func mayHaveNetEffect(name string) bool {
	return netOperationMethodName(name) || knownNetHandleMethod(name)
}

type netOperation struct {
	action   string
	target   string
	line     int
	cap      CapabilityString
	evidence string
}

type originUseTokenKey struct {
	token  acquisitionToken
	file   string
	offset int
}

type handleOrigin string

const (
	originUnknown handleOrigin = ""
	originConnect handleOrigin = "connect"
	originListen  handleOrigin = "listen"
)

// classifyNetOperations uses resolved package objects and receiver origins to
// separate dials, listeners, and explicit name lookups. It intentionally keeps
// unknown methods, unrecognized net APIs, and escaped handles coarse.
func classifyNetOperations(scope *sourceScope, infos map[string]*types.Info) []DetectedCapability {
	return classifyNetOperationsWithFlow(scope, infos, buildHelperOriginFlow(scope, infos))
}

func classifyNetOperationsWithFlow(scope *sourceScope, infos map[string]*types.Info, helperFlow *helperOriginFlow) []DetectedCapability {
	var result []DetectedCapability
	factsByUseToken := make(map[originUseTokenKey][]helperOriginFact, len(helperFlow.facts))
	for _, fact := range helperFlow.facts {
		key := originUseTokenKey{token: fact.Token, file: fact.Use.file, offset: fact.Use.offset}
		factsByUseToken[key] = append(factsByUseToken[key], fact)
	}
	for key := range factsByUseToken {
		facts := factsByUseToken[key]
		sort.Slice(facts, func(i, j int) bool {
			if facts[i].Function.scope != facts[j].Function.scope {
				return facts[i].Function.scope < facts[j].Function.scope
			}
			if facts[i].Function.packagePath != facts[j].Function.packagePath {
				return facts[i].Function.packagePath < facts[j].Function.packagePath
			}
			if facts[i].Function.file != facts[j].Function.file {
				return facts[i].Function.file < facts[j].Function.file
			}
			if facts[i].Function.offset != facts[j].Function.offset {
				return facts[i].Function.offset < facts[j].Function.offset
			}
			if facts[i].ParameterOrdinal != facts[j].ParameterOrdinal {
				return facts[i].ParameterOrdinal < facts[j].ParameterOrdinal
			}
			return facts[i].ResultOrdinal < facts[j].ResultOrdinal
		})
		factsByUseToken[key] = facts
	}
	scope.analysisErrors = append(scope.analysisErrors, helperFlow.errors...)
	result = append(result, helperFlow.coarseFindings...)
	for name, file := range scope.files {
		if isGeneratedCapabilityFile(name) {
			continue
		}
		info := infos[name]
		if info == nil {
			continue
		}
		origins := inferHandleOrigins(file, info)
		typeSelectors := netTypeSelectors(file)
		calledSelectors := map[*ast.SelectorExpr]bool{}
		calledIdentifiers := map[*ast.Ident]bool{}
		selectorNames := map[*ast.Ident]bool{}
		ast.Inspect(file, func(node ast.Node) bool {
			if selector, ok := node.(*ast.SelectorExpr); ok {
				selectorNames[selector.Sel] = true
			}
			return true
		})
		ast.Inspect(file, func(node ast.Node) bool {
			call, ok := node.(*ast.CallExpr)
			if !ok {
				return true
			}
			fn, receiver, methodExpr := resolvedNetFunction(call.Fun, info)
			if fn == nil {
				if selector, ok := call.Fun.(*ast.SelectorExpr); ok && mayHaveNetEffect(selector.Sel.Name) {
					line := scope.fset.Position(call.Pos()).Line
					result = append(result, DetectedCapability{File: name, Line: line, Capability: "net:*:*", Evidence: "unresolved network method call", source: physicalSourcePosition(name, scope.fset, call.Pos())})
				}
				return true
			}
			if methodExpr {
				if fn.Pkg() != nil && fn.Pkg().Path() == "net" && !pureNetFunction(fn.Name()) && !pureNetMethod(fn.Name()) && (netOperationMethodName(fn.Name()) || knownNetHandleMethod(fn.Name())) {
					line := scope.fset.Position(call.Pos()).Line
					result = append(result, DetectedCapability{File: name, Line: line, Capability: "net:*:*", Evidence: "net method expression has an explicit receiver and remains coarse", source: physicalSourcePosition(name, scope.fset, call.Pos())})
				}
				return true
			}
			if selector, ok := call.Fun.(*ast.SelectorExpr); ok {
				calledSelectors[selector] = true
			} else if ident, ok := call.Fun.(*ast.Ident); ok {
				calledIdentifiers[ident] = true
			}
			line := scope.fset.Position(call.Pos()).Line
			if fn.Pkg() == nil || fn.Pkg().Path() != "net" {
				if selector, ok := call.Fun.(*ast.SelectorExpr); ok && netOperationMethodName(selector.Sel.Name) {
					keys := findingOriginKeys(helperFlow, factsByUseToken, scope.fset, scope.name, name, selector.X, info, "receiver", -1)
					result = append(result, DetectedCapability{File: name, Line: line, Capability: "net:*:*", Evidence: "network-like method receiver is not statically classified", source: physicalSourcePosition(name, scope.fset, call.Pos()), orderToken: keys})
				}
				return true
			}
			helperOrigin := originUnknown
			if selector, ok := call.Fun.(*ast.SelectorExpr); ok {
				helperOrigin = helperFlow.originForReceiver(name, selector.X, scope.fset)
			}
			if op, known := classifyNetCall(fn, receiver, call, info, origins, helperOrigin, line); known {
				if op.cap != "" {
					keys := acquisitionFindingOrderKey(scope.fset, scope.name, name, call, info)
					result = append(result, DetectedCapability{File: name, Line: line, Capability: op.cap, Evidence: op.evidence, source: physicalSourcePosition(name, scope.fset, call.Pos()), orderToken: keys})
				}
			} else {
				var receiverExpr ast.Expr
				if selector, ok := call.Fun.(*ast.SelectorExpr); ok {
					receiverExpr = selector.X
				}
				keys := findingOriginKeys(helperFlow, factsByUseToken, scope.fset, scope.name, name, receiverExpr, info, "receiver", -1)
				result = append(result, DetectedCapability{File: name, Line: line, Capability: "net:*:*", Evidence: "unclassified net operation", source: physicalSourcePosition(name, scope.fset, call.Pos()), orderToken: keys})
			}
			return true
		})
		// A network function value can later be invoked through an alias; keep it
		// coarse unless its pure formatting/parsing behavior is known.
		ast.Inspect(file, func(node ast.Node) bool {
			sel, ok := node.(*ast.SelectorExpr)
			if !ok || sel.Sel == nil {
				return true
			}
			if typeSelectors[sel] {
				return true
			}
			obj, _ := info.Uses[sel.Sel].(*types.Func)
			if selection := info.Selections[sel]; selection != nil {
				obj, _ = selection.Obj().(*types.Func)
			}
			if pureNetFunction(sel.Sel.Name) || pureNetMethod(sel.Sel.Name) {
				return true
			}
			if (obj == nil || obj.Pkg() == nil || obj.Pkg().Path() != "net") && !mayHaveNetEffect(sel.Sel.Name) {
				return true
			}
			if obj != nil && obj.Pkg() != nil && obj.Pkg().Path() == "net" && (pureNetFunction(obj.Name()) || pureNetMethod(obj.Name())) {
				return true
			}
			if calledSelectors[sel] {
				return true
			}
			line := scope.fset.Position(sel.Pos()).Line
			result = append(result, DetectedCapability{File: name, Line: line, Capability: "net:*:*", Evidence: "net operation used as a function value", source: physicalSourcePosition(name, scope.fset, sel.Pos())})
			return true
		})
		// Dot-imported net functions have no SelectorExpr. A function value
		// extracted from one still carries a resolved *types.Func in Uses.
		ast.Inspect(file, func(node ast.Node) bool {
			ident, ok := node.(*ast.Ident)
			if !ok || calledIdentifiers[ident] || selectorNames[ident] {
				return true
			}
			fn, _ := info.Uses[ident].(*types.Func)
			if fn == nil || fn.Pkg() == nil || fn.Pkg().Path() != "net" || pureNetFunction(fn.Name()) {
				return true
			}
			line := scope.fset.Position(ident.Pos()).Line
			result = append(result, DetectedCapability{File: name, Line: line, Capability: "net:*:*", Evidence: "net operation used as a function value", source: physicalSourcePosition(name, scope.fset, ident.Pos())})
			return true
		})
		// Unresolved I/O on typed network handles remains coarse. Acquired
		// handles are exempt only for the explicitly modeled methods.
		ast.Inspect(file, func(node ast.Node) bool {
			call, ok := node.(*ast.CallExpr)
			if !ok {
				return true
			}
			selector, ok := call.Fun.(*ast.SelectorExpr)
			if !ok || info.Selections[selector] == nil {
				return true
			}
			receiverType := info.TypeOf(selector.X)
			if !isNetHandleType(receiverType) {
				return true
			}
			method := selector.Sel.Name
			origin := helperFlow.originForReceiver(name, selector.X, scope.fset)
			if origin == originUnknown {
				origin = originOfExpr(selector.X, info, origins)
			}
			if knownNetHandleMethod(method) && origin != originUnknown {
				return true
			}
			// Accept is meaningful only on a statically proven listener.
			if method == "Accept" && origin == originListen {
				return true
			}
			if knownNetHandleMethod(method) {
				line := scope.fset.Position(call.Pos()).Line
				keys := findingOriginKeys(helperFlow, factsByUseToken, scope.fset, scope.name, name, selector.X, info, "receiver", -1)
				result = append(result, DetectedCapability{File: name, Line: line, Capability: "net:*:*", Evidence: "network handle has unresolved origin or operation", source: physicalSourcePosition(name, scope.fset, call.Pos()), orderToken: keys})
			}
			return true
		})
		// Passing a network handle to an unknown helper can hide I/O. Keep this
		// conservative, except for the standard io adapters whose operation is
		// bounded by the handle's already classified acquisition.
		ast.Inspect(file, func(node ast.Node) bool {
			call, ok := node.(*ast.CallExpr)
			if !ok {
				return true
			}
			for _, use := range netHandleArgumentUses(call, info) {
				if use.resultOrdinal < 0 && !helperFlow.budgetExceeded && helperFlow.precisionAllowed && helperFlow.supportedArgs[call][use.argumentOrdinal] {
					continue
				}
				if use.resultOrdinal < 0 && !use.variadicSpread && isKnownIOAdapter(call, info, origins) && originOfExpr(use.expression, info, origins) != originUnknown {
					continue
				}
				ordinal := use.formalOrdinal
				evidence := "network handle escapes to an unclassified call"
				if use.resultOrdinal >= 0 {
					ordinal = use.resultOrdinal
					evidence = fmt.Sprintf("tuple result ordinal %d passed as a network handle remains coarse", use.resultOrdinal)
				} else if use.variadicSpread {
					evidence = "network handle slice escapes through a variadic spread"
				}
				line := scope.fset.Position(use.expression.Pos()).Line
				keys := findingOriginKeys(helperFlow, factsByUseToken, scope.fset, scope.name, name, use.expression, info, "argument", ordinal)
				result = append(result, DetectedCapability{File: name, Line: line, Capability: "net:*:*", Evidence: evidence, source: physicalSourcePosition(name, scope.fset, use.expression.Pos()), orderToken: keys, orderOrdinal: ordinal})
			}
			return true
		})
	}
	return result
}

type netHandleArgumentUse struct {
	argumentOrdinal int
	resultOrdinal   int
	formalOrdinal   int
	expression      ast.Expr
	variadicSpread  bool
}

// netHandleArgumentUses derives source obligations independently of the A1
// proof map. It includes interface-assignable concrete values and each handle
// slot expanded from a multi-result expression.
func expandedCallResultTypes(expression ast.Expr, info *types.Info) []types.Type {
	if info == nil || expression == nil {
		return nil
	}
	if tuple, ok := info.TypeOf(expression).(*types.Tuple); ok {
		results := make([]types.Type, tuple.Len())
		for index := range results {
			results[index] = tuple.At(index).Type()
		}
		return results
	}
	call, ok := expression.(*ast.CallExpr)
	if !ok {
		return nil
	}
	functionType := info.TypeOf(call.Fun)
	if functionType == nil {
		return nil
	}
	signature, _ := functionType.Underlying().(*types.Signature)
	if signature == nil || signature.Results().Len() < 2 {
		return nil
	}
	results := make([]types.Type, signature.Results().Len())
	for index := range results {
		results[index] = signature.Results().At(index).Type()
	}
	return results
}

func netHandleArgumentUses(call *ast.CallExpr, info *types.Info) []netHandleArgumentUse {
	if call == nil || info == nil {
		return nil
	}
	var signature *types.Signature
	if functionType := info.TypeOf(call.Fun); functionType != nil {
		signature, _ = functionType.Underlying().(*types.Signature)
	}
	formalTypeForArgument := func(argumentOrdinal int) (types.Type, bool) {
		if signature == nil || signature.Params().Len() == 0 {
			return nil, false
		}
		last := signature.Params().Len() - 1
		if !signature.Variadic() {
			if argumentOrdinal < signature.Params().Len() {
				return signature.Params().At(argumentOrdinal).Type(), false
			}
			return nil, false
		}
		lastType := signature.Params().At(last).Type()
		if call.Ellipsis.IsValid() && argumentOrdinal == len(call.Args)-1 {
			return lastType, true
		}
		if argumentOrdinal < last {
			return signature.Params().At(argumentOrdinal).Type(), false
		}
		if slice, ok := lastType.Underlying().(*types.Slice); ok {
			return slice.Elem(), false
		}
		return nil, false
	}
	actualCouldBeHandle := func(actual, formal types.Type, spread bool) bool {
		if actual == nil {
			return isNetHandleType(formal)
		}
		if isNetHandleType(actual) {
			return true
		}
		if formal != nil && isNetHandleType(formal) && types.AssignableTo(actual, formal) {
			return true
		}
		if spread && formal != nil {
			if slice, ok := formal.Underlying().(*types.Slice); ok && isNetHandleType(slice.Elem()) && types.AssignableTo(actual, formal) {
				return true
			}
		}
		return false
	}
	var uses []netHandleArgumentUse
	seen := make(map[[2]int]bool)
	add := func(argumentOrdinal, resultOrdinal, formalOrdinal int, expression ast.Expr, spread bool) {
		key := [2]int{argumentOrdinal, resultOrdinal}
		if seen[key] {
			return
		}
		seen[key] = true
		uses = append(uses, netHandleArgumentUse{argumentOrdinal: argumentOrdinal, resultOrdinal: resultOrdinal, formalOrdinal: formalOrdinal, expression: expression, variadicSpread: spread})
	}
	if len(call.Args) == 1 {
		resultTypes := expandedCallResultTypes(call.Args[0], info)
		if len(resultTypes) > 1 {
			for resultOrdinal, resultType := range resultTypes {
				formalOrdinal := resultOrdinal
				formal, spread := formalTypeForArgument(formalOrdinal)
				if actualCouldBeHandle(resultType, formal, spread) {
					add(0, resultOrdinal, formalOrdinal, call.Args[0], spread)
				}
			}
			return uses
		}
	}
	for argumentOrdinal, expression := range call.Args {
		formal, spread := formalTypeForArgument(argumentOrdinal)
		if actualCouldBeHandle(info.TypeOf(expression), formal, spread) {
			add(argumentOrdinal, -1, argumentOrdinal, expression, spread)
		}
	}
	return uses
}

func acquisitionFindingOrderKey(fset *token.FileSet, scope, file string, call *ast.CallExpr, info *types.Info) []findingOriginKey {
	if token, ok := acquisitionTokenForCall(scope, file, call, info, fset); ok {
		return []findingOriginKey{{present: true, scope: token.scope, file: normalizedFindingPath(token.file), offset: token.offset, kind: token.kind, action: token.action, target: token.target, resultOrdinal: token.resultOrdinal, parameterOrdinal: -1, role: "acquisition"}}
	}
	return nil
}

func findingOriginKeys(flow *helperOriginFlow, facts map[originUseTokenKey][]helperOriginFact, fset *token.FileSet, scope, file string, receiver ast.Expr, info *types.Info, role string, useOrdinal int) []findingOriginKey {
	if flow != nil && receiver != nil && isNetHandleType(info.TypeOf(receiver)) {
		tokens := sortedAcquisitionTokens(flow.tokensForExpr(receiver, info, scope, file))
		if len(tokens) != 0 {
			keys := make([]findingOriginKey, 0, len(tokens))
			useOffset := physicalSourceOffset(fset, receiver.Pos())
			for _, token := range tokens {
				base := findingOriginKey{present: true, scope: token.scope, file: normalizedFindingPath(token.file), offset: token.offset, kind: token.kind, action: token.action, target: token.target, resultOrdinal: token.resultOrdinal, parameterOrdinal: -1, helperResultOrdinal: -1, useOrdinal: useOrdinal, role: role, useFile: normalizedFindingPath(file), useOffset: useOffset}
				matchingFacts := facts[originUseTokenKey{token: token, file: file, offset: useOffset}]
				if len(matchingFacts) == 0 {
					keys = append(keys, base)
					continue
				}
				for _, fact := range matchingFacts {
					key := base
					key.helperScope, key.helperPackage, key.helperFile, key.helperOffset = fact.Function.scope, fact.Function.packagePath, normalizedFindingPath(fact.Function.file), fact.Function.offset
					key.parameterOrdinal, key.helperResultOrdinal = fact.ParameterOrdinal, fact.ResultOrdinal
					keys = append(keys, key)
				}
			}
			return keys
		}
	}
	return nil
}

func originForTokenSet(tokens helperTokenSet, unknown bool) (handleOrigin, bool) {
	if unknown || len(tokens) == 0 {
		return originUnknown, false
	}
	origin := handleOrigin("")
	for tokenValue := range tokens {
		candidate := originUnknown
		switch tokenValue.action {
		case "connect":
			candidate = originConnect
		case "listen":
			candidate = originListen
		default:
			return originUnknown, false
		}
		if origin == "" {
			origin = candidate
		} else if origin != candidate {
			return originUnknown, false
		}
	}
	return origin, origin != originUnknown
}

func resolvedNetFunction(expr ast.Expr, info *types.Info) (*types.Func, types.Type, bool) {
	switch value := expr.(type) {
	case *ast.SelectorExpr:
		if selection := info.Selections[value]; selection != nil {
			fn, _ := selection.Obj().(*types.Func)
			return fn, selection.Recv(), selection.Kind() == types.MethodExpr
		}
		fn, _ := info.Uses[value.Sel].(*types.Func)
		if fn != nil {
			return fn, nil, false
		}
	case *ast.Ident:
		fn, _ := info.Uses[value].(*types.Func)
		return fn, nil, false
	}
	return nil, nil, false
}

func classifyNetCall(fn *types.Func, receiver types.Type, call *ast.CallExpr, info *types.Info, origins map[types.Object]handleOrigin, helperOrigin handleOrigin, line int) (netOperation, bool) {
	name := fn.Name()
	if pureNetFunction(name) || pureNetMethod(name) {
		return netOperation{}, true
	}
	if fn.Type() == nil {
		return netOperation{}, false
	}
	sig, _ := fn.Type().(*types.Signature)
	isMethod := sig != nil && sig.Recv() != nil
	if isMethod {
		originForReceiver := func(expression ast.Expr) handleOrigin {
			if helperOrigin != originUnknown {
				return helperOrigin
			}
			return originOfExpr(expression, info, origins)
		}
		switch name {
		case "Dial", "DialContext":
			if !isNetNamedType(receiver, "Dialer") {
				return netOperation{}, false
			}
			return networkOperation("connect", call, info, line, name, true)
		case "Listen", "ListenPacket":
			if !isNetNamedType(receiver, "ListenConfig") {
				return netOperation{}, false
			}
			return networkOperation("listen", call, info, line, name, true)
		case "LookupHost", "LookupAddr", "LookupCNAME", "LookupIP", "LookupNetIP", "LookupMX", "LookupNS", "LookupSRV", "LookupTXT":
			if !isNetNamedType(receiver, "Resolver") {
				return netOperation{}, false
			}
			return dnsOperation(call, info, line, name, true)
		case "Accept":
			if originForReceiver(call.Fun.(*ast.SelectorExpr).X) == originListen {
				return netOperation{}, true
			}
			return netOperation{}, false
		case "WriteTo":
			// PacketConn.WriteTo selects a destination per call. A listener or
			// connected handle's origin does not bound that destination.
			return netOperation{}, false
		case "Read", "Write", "Close", "Addr", "LocalAddr", "RemoteAddr", "SetDeadline", "SetReadDeadline", "SetWriteDeadline", "ReadFrom":
			selector, _ := call.Fun.(*ast.SelectorExpr)
			if selector != nil && originForReceiver(selector.X) != originUnknown {
				return netOperation{}, true
			}
			return netOperation{}, false
		default:
			return netOperation{}, false
		}
	}
	switch name {
	case "Dial", "DialTimeout":
		return networkOperation("connect", call, info, line, name, false)
	case "Listen", "ListenPacket":
		return networkOperation("listen", call, info, line, name, false)
	case "LookupHost", "LookupAddr", "LookupCNAME", "LookupIP", "LookupNetIP", "LookupMX", "LookupNS", "LookupSRV", "LookupTXT":
		return dnsOperation(call, info, line, name, false)
	case "LookupPort":
		return netOperation{}, false
	default:
		return netOperation{}, false
	}
}

func networkOperation(action string, call *ast.CallExpr, info *types.Info, line int, name string, method bool) (netOperation, bool) {
	index := 0
	if method && (name == "DialContext" || name == "Listen" || name == "ListenPacket") {
		index = 1
	}
	if len(call.Args) <= index+1 {
		return netOperation{}, false
	}
	network, networkOK := stringConstant(call.Args[index], info)
	if !networkOK || !supportedNetwork(network) {
		return netOperation{}, false
	}
	host, port, addressKnown := staticAddressParts(call.Args[index+1], info)
	if !addressKnown {
		host, port = "*", "*"
	} else {
		if host == "" {
			host = "*"
		}
		if port == "" {
			port = "*"
		}
		host = canonicalNetHost(host)
		if strings.Contains(host, ":") {
			host = "[" + strings.Trim(host, "[]") + "]"
		}
	}
	target := host + ":" + port
	capability := CapabilityString("net:" + action + ":" + target)
	return netOperation{action: action, target: target, line: line, cap: capability, evidence: "net." + name + " " + action + " call"}, true
}

func staticAddressParts(expr ast.Expr, info *types.Info) (string, string, bool) {
	if value, ok := stringConstant(expr, info); ok {
		host, port, err := net.SplitHostPort(value)
		if err == nil {
			return host, port, true
		}
		return "", "", false
	}
	call, ok := expr.(*ast.CallExpr)
	if !ok {
		return "", "", false
	}
	fn, _, _ := resolvedNetFunction(call.Fun, info)
	if fn == nil || fn.Pkg() == nil || fn.Pkg().Path() != "net" || fn.Name() != "JoinHostPort" || len(call.Args) != 2 {
		return "", "", false
	}
	host, hostOK := stringConstant(call.Args[0], info)
	port, portOK := stringConstant(call.Args[1], info)
	if !hostOK {
		host = "*"
	}
	if !portOK {
		port = "*"
	}
	return host, port, true
}

func dnsOperation(call *ast.CallExpr, info *types.Info, line int, name string, method bool) (netOperation, bool) {
	index := 0
	if method {
		index = 1 // context is the first resolver method argument
		switch name {
		case "LookupIP":
			index = 2
		case "LookupNetIP":
			index = 2
		case "LookupSRV":
			index = 3
		}
	} else {
		switch name {
		case "LookupSRV":
			index = 2
		}
	}
	if len(call.Args) <= index {
		return netOperation{}, false
	}
	host, ok := stringConstant(call.Args[index], info)
	if !ok {
		host = "*"
	}
	return netOperation{action: "dns", target: host, line: line, cap: CapabilityString("net:dns:" + host), evidence: "net." + name + " DNS lookup"}, true
}

func stringConstant(expr ast.Expr, info *types.Info) (string, bool) {
	value, ok := info.Types[expr]
	if !ok || value.Value == nil || value.Value.Kind() != constant.String {
		return "", false
	}
	return constant.StringVal(value.Value), true
}

func supportedNetwork(network string) bool {
	switch network {
	case "tcp", "tcp4", "tcp6", "udp", "udp4", "udp6":
		return true
	default:
		return false
	}
}

func isNetNamedType(t types.Type, name string) bool {
	if t == nil {
		return false
	}
	t = types.Unalias(t)
	if pointer, ok := t.(*types.Pointer); ok {
		t = types.Unalias(pointer.Elem())
	}
	named, ok := t.(*types.Named)
	return ok && named.Obj().Pkg() != nil && named.Obj().Pkg().Path() == "net" && named.Obj().Name() == name
}

func isNetHandleType(t types.Type) bool {
	if t == nil {
		return false
	}
	t = types.Unalias(t)
	if pointer, ok := t.(*types.Pointer); ok {
		t = types.Unalias(pointer.Elem())
	}
	named, ok := t.(*types.Named)
	if !ok || named.Obj().Pkg() == nil || named.Obj().Pkg().Path() != "net" {
		return false
	}
	switch named.Obj().Name() {
	case "Conn", "Listener", "PacketConn", "TCPConn", "UDPConn", "IPConn", "UnixConn", "TCPListener", "UnixListener":
		return true
	default:
		return false
	}
}

func isNetListenerType(t types.Type) bool {
	return isNetNamedType(t, "Listener") || isNetNamedType(t, "TCPListener") || isNetNamedType(t, "UnixListener")
}

func knownNetHandleMethod(method string) bool {
	switch method {
	case "Accept", "Read", "Write", "Close", "Addr", "LocalAddr", "RemoteAddr", "SetDeadline", "SetReadDeadline", "SetWriteDeadline", "ReadFrom", "WriteTo":
		return true
	default:
		return false
	}
}

func inferHandleOrigins(file *ast.File, info *types.Info) map[types.Object]handleOrigin {
	assignments := make(map[types.Object][]ast.Expr)
	unknown := make(map[types.Object]bool)
	markUnknownObject := func(obj types.Object) {
		if obj == nil || !isNetHandleType(obj.Type()) {
			return
		}
		// Package variables can be assigned from other files or through other
		// functions, so a file-local acquisition is not sufficient provenance.
		if pkg := obj.Pkg(); pkg != nil && obj.Parent() == pkg.Scope() {
			unknown[obj] = true
		}
	}
	markUnknownFields := func(fields *ast.FieldList) {
		if fields == nil {
			return
		}
		for _, field := range fields.List {
			for _, name := range field.Names {
				obj := info.Defs[name]
				if obj != nil && isNetHandleType(obj.Type()) {
					unknown[obj] = true
				}
			}
		}
	}
	add := func(ident *ast.Ident, expr ast.Expr) {
		obj := info.Defs[ident]
		if obj == nil {
			obj = info.Uses[ident]
		}
		if obj == nil {
			return
		}
		markUnknownObject(obj)
		assignments[obj] = append(assignments[obj], expr)
	}
	ast.Inspect(file, func(node ast.Node) bool {
		switch value := node.(type) {
		case *ast.FuncDecl:
			markUnknownFields(value.Recv)
			if value.Type != nil {
				markUnknownFields(value.Type.Params)
				markUnknownFields(value.Type.Results)
			}
		case *ast.FuncLit:
			if value.Type != nil {
				markUnknownFields(value.Type.Params)
				markUnknownFields(value.Type.Results)
			}
		case *ast.AssignStmt:
			for i, lhs := range value.Lhs {
				ident, ok := unparenthesizedIdent(lhs)
				if !ok {
					continue
				}
				var rhs ast.Expr
				if len(value.Rhs) == 1 {
					rhs = value.Rhs[0]
				} else if i < len(value.Rhs) {
					rhs = value.Rhs[i]
				}
				if rhs == nil {
					unknown[info.Uses[ident]] = true
				} else {
					add(ident, rhs)
				}
			}
		case *ast.ValueSpec:
			for i, name := range value.Names {
				markUnknownObject(info.Defs[name])
				if i >= len(value.Values) {
					obj := info.Defs[name]
					if obj != nil && isNetHandleType(obj.Type()) {
						unknown[obj] = true
					}
					continue
				}
				add(name, value.Values[i])
			}
		case *ast.RangeStmt:
			// Range assignments rebind their existing destination objects but are
			// represented separately from ordinary assignment statements.
			for _, destination := range []ast.Expr{value.Key, value.Value} {
				ident, ok := unparenthesizedIdent(destination)
				if !ok {
					continue
				}
				obj := info.Uses[ident]
				if obj == nil {
					obj = info.Defs[ident]
				}
				markUnknownObject(obj)
				if obj != nil && isNetHandleType(obj.Type()) {
					unknown[obj] = true
				}
			}
		}
		return true
	})
	// Taking a handle's address allows mutation through an alias, which this
	// bounded intraprocedural provenance analysis does not follow.
	ast.Inspect(file, func(node ast.Node) bool {
		unary, ok := node.(*ast.UnaryExpr)
		if !ok || unary.Op != token.AND {
			return true
		}
		if ident, ok := unparenthesizedIdent(unary.X); ok {
			obj := info.Uses[ident]
			if obj == nil {
				obj = info.Defs[ident]
			}
			if obj != nil && isNetHandleType(obj.Type()) {
				unknown[obj] = true
			}
		}
		return true
	})
	origins := make(map[types.Object]handleOrigin)
	for obj := range unknown {
		if obj != nil {
			origins[obj] = originUnknown
		}
	}
	for iteration := 0; iteration < len(assignments)+1; iteration++ {
		changed := false
		for obj, values := range assignments {
			if unknown[obj] || len(values) != 1 {
				continue
			}
			candidate := handleOrigin("")
			valid := true
			for _, expr := range values {
				origin := directOrigin(expr, info, origins)
				if origin == originUnknown {
					valid = false
					break
				}
				if candidate == "" {
					candidate = origin
				} else if candidate != origin {
					valid = false
					break
				}
			}
			if valid && candidate != "" && origins[obj] != candidate {
				origins[obj] = candidate
				changed = true
			}
		}
		if !changed {
			break
		}
	}
	return origins
}

func unparenthesizedIdent(expr ast.Expr) (*ast.Ident, bool) {
	for {
		paren, ok := expr.(*ast.ParenExpr)
		if !ok {
			break
		}
		expr = paren.X
	}
	ident, ok := expr.(*ast.Ident)
	return ident, ok
}

func directOrigin(expr ast.Expr, info *types.Info, origins map[types.Object]handleOrigin) handleOrigin {
	call, ok := expr.(*ast.CallExpr)
	if ok {
		fn, receiver, _ := resolvedNetFunction(call.Fun, info)
		if fn == nil || fn.Pkg() == nil || fn.Pkg().Path() != "net" {
			return originUnknown
		}
		sig, _ := fn.Type().(*types.Signature)
		if sig == nil || sig.Recv() == nil {
			switch fn.Name() {
			case "Dial", "DialTimeout":
				return originConnect
			case "Listen", "ListenPacket":
				return originListen
			}
		} else {
			if fn.Name() == "Accept" && isNetListenerType(receiver) {
				selector, _ := call.Fun.(*ast.SelectorExpr)
				if selector != nil && originOfExpr(selector.X, info, origins) == originListen {
					return originListen
				}
			}
			if (fn.Name() == "Dial" || fn.Name() == "DialContext") && isNetNamedType(receiver, "Dialer") {
				return originConnect
			}
			if (fn.Name() == "Listen" || fn.Name() == "ListenPacket") && isNetNamedType(receiver, "ListenConfig") {
				return originListen
			}
		}
	}
	return originOfExpr(expr, info, origins)
}

func originOfExpr(expr ast.Expr, info *types.Info, origins map[types.Object]handleOrigin) handleOrigin {
	for {
		paren, ok := expr.(*ast.ParenExpr)
		if !ok {
			break
		}
		expr = paren.X
	}
	ident, ok := expr.(*ast.Ident)
	if ok {
		obj := info.Uses[ident]
		if obj == nil {
			obj = info.Defs[ident]
		}
		return origins[obj]
	}
	return originUnknown
}

func isKnownIOAdapter(call *ast.CallExpr, info *types.Info, origins map[types.Object]handleOrigin) bool {
	fn, _, _ := resolvedNetFunction(call.Fun, info)
	if fn == nil || fn.Pkg() == nil || fn.Pkg().Path() != "io" {
		return false
	}
	switch fn.Name() {
	case "Copy", "CopyBuffer", "CopyN", "ReadAll", "ReadAtLeast", "ReadFull", "WriteString":
		for _, arg := range call.Args {
			if isNetHandleType(info.TypeOf(arg)) && originOfExpr(arg, info, origins) == originUnknown {
				return false
			}
		}
		return true
	default:
		return false
	}
}

// capabilityAuthorized applies exact action and target checks for net. A
// known literal cannot authorize an unknown component; only a wildcard grant
// can cover that component.
func capabilityAuthorized(manifest *ManifestData, capability CapabilityString) bool {
	text := string(capability)
	if !strings.HasPrefix(text, "net:") {
		return manifest.Declared[capability]
	}
	parts := strings.SplitN(text, ":", 3)
	if len(parts) != 3 {
		return false
	}
	for _, grant := range manifest.NetGrants {
		grantParts := strings.SplitN(string(grant), ":", 3)
		if len(grantParts) != 3 || grantParts[1] != parts[1] {
			continue
		}
		if parts[1] == "dns" {
			if grantParts[2] == "*" || grantParts[2] == parts[2] {
				return true
			}
			continue
		}
		grantHost, grantPort, grantOK := splitNetTarget(grantParts[2])
		observedHost, observedPort, observedOK := splitNetTarget(parts[2])
		if grantOK && observedOK && netTargetPartMatches(grantHost, observedHost) && netTargetPartMatches(grantPort, observedPort) {
			return true
		}
	}
	return false
}

func splitNetTarget(target string) (string, string, bool) {
	if target == "*:*" {
		return "*", "*", true
	}
	if strings.HasPrefix(target, "[") {
		host, port, err := net.SplitHostPort(target)
		return canonicalNetHost(host), port, err == nil
	}
	index := strings.LastIndex(target, ":")
	if index < 0 {
		return "", "", false
	}
	host, port := target[:index], target[index+1:]
	if strings.Contains(host, ":") {
		return "", "", false
	}
	return canonicalNetHost(host), port, true
}

func canonicalNetHost(host string) string {
	if host == "" || host == "*" {
		return host
	}
	if zoneIndex := strings.LastIndex(host, "%"); zoneIndex >= 0 {
		if address := net.ParseIP(host[:zoneIndex]); address != nil {
			return address.String() + host[zoneIndex:]
		}
	}
	if address := net.ParseIP(host); address != nil {
		return address.String()
	}
	return host
}

func netTargetPartMatches(grant, observed string) bool {
	return grant == "*" || (observed != "*" && grant == observed)
}
