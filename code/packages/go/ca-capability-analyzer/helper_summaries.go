package main

import (
	"fmt"
	"go/ast"
	"go/token"
	"go/types"
	"sort"
	"strings"
)

const (
	maxHelperSummaryBodies       = 128
	maxHelperCallerUses          = 4096
	maxHelperDirectCallsites     = 512
	maxHelperTrackedObjectUses   = 4096
	maxHelperTrackedSlotsPerBody = 32
	maxHelperForwardingHops      = 8
	maxHelperTransferWork        = 65536
)

type helperFunctionKey struct {
	scope       string
	packagePath string
	file        string
	offset      int
}

type helperSourceUse struct {
	file   string
	offset int
}

type acquisitionToken struct {
	scope         string
	file          string
	offset        int
	kind          string
	action        string
	target        string
	resultOrdinal int
}

type helperOriginFact struct {
	Token            acquisitionToken
	Function         helperFunctionKey
	ParameterOrdinal int
	ResultOrdinal    int
	Use              helperSourceUse
}

type directHelperReturn struct {
	parameterOrdinal int
	resultOrdinal    int
	use              helperSourceUse
}

type directHelperParameter struct {
	ordinal int
	object  *types.Var
	safe    bool
	uses    []helperSourceUse
}

type directHelperFunction struct {
	key        helperFunctionKey
	decl       *ast.FuncDecl
	info       *types.Info
	object     *types.Func
	params     []*directHelperParameter
	returns    []directHelperReturn
	calls      []*directHelperCall
	allUses    []helperSourceUse
	coarseUses []DetectedCapability
	validUses  bool
}

type directHelperCall struct {
	caller         *directHelperFunction
	callee         *directHelperFunction
	call           *ast.CallExpr
	info           *types.Info
	file           string
	offset         int
	callerObject   *types.Func
	inClosure      bool
	effectBoundary bool
	argToParams    map[int]int
}

type helperSummaryCounts struct {
	Bodies       int
	CallerUses   int
	Callsites    int
	ObjectUses   int
	SlotsPerBody map[helperFunctionKey]int
	MaxHops      int
	Work         int
}

type helperSummaryBudgetFailure struct {
	Counter string
	Scope   string
	File    string
	Offset  int
	Count   int
	Limit   int
}

type directHelperAnalysis struct {
	scope                  string
	fset                   *token.FileSet
	functions              []*directHelperFunction
	callSites              []*directHelperCall
	byObject               map[*types.Func]*directHelperFunction
	byKey                  map[helperFunctionKey]*directHelperFunction
	parents                map[string]map[ast.Node]ast.Node
	counts                 helperSummaryCounts
	budgetError            []helperSummaryBudgetFailure
	preflightFailures      []helperSummaryBudgetFailure
	contextCallerUseCounts map[helperFunctionKey]int
}

type helperTokenSet map[acquisitionToken]struct{}

type helperOriginFlow struct {
	analysis          *directHelperAnalysis
	files             map[string]*ast.File
	infos             map[string]*types.Info
	objects           map[types.Object]helperTokenSet
	unknownObjects    map[types.Object]bool
	unknownParameters map[*directHelperParameter]bool
	supportedArgs     map[*ast.CallExpr]map[int]bool
	depths            map[types.Object]map[acquisitionToken]int
	resultSafe        map[*ast.CallExpr]bool
	callsiteByCall    map[*ast.CallExpr]*directHelperCall
	facts             []helperOriginFact
	tokenCreations    int
	transferWork      int
	budgetExceeded    bool
	precisionAllowed  bool
	errors            []string
	coarseFindings    []DetectedCapability
}

// analyzeDirectHelperSummaries inventories every typed function-object use in
// this source context before it permits a same-scope direct helper summary.
// It intentionally analyzes only private, non-generic, non-variadic free
// functions with source bodies.
func analyzeDirectHelperSummaries(scope string, files map[string]*ast.File, infos map[string]*types.Info, fset *token.FileSet) *directHelperAnalysis {
	analysis := &directHelperAnalysis{
		scope:    scope,
		fset:     fset,
		byObject: make(map[*types.Func]*directHelperFunction),
		byKey:    make(map[helperFunctionKey]*directHelperFunction),
		parents:  make(map[string]map[ast.Node]ast.Node),
		counts:   helperSummaryCounts{SlotsPerBody: make(map[helperFunctionKey]int)},
	}
	fileNames := make([]string, 0, len(files))
	for name := range files {
		fileNames = append(fileNames, name)
	}
	sort.Strings(fileNames)

	for _, name := range fileNames {
		file := files[name]
		info := infos[name]
		if file == nil || info == nil || isGeneratedCapabilityFile(name) {
			continue
		}
		for _, declaration := range file.Decls {
			decl, ok := declaration.(*ast.FuncDecl)
			if !ok || decl.Recv != nil || decl.Body == nil || decl.Name == nil || token.IsExported(decl.Name.Name) {
				continue
			}
			object, _ := info.Defs[decl.Name].(*types.Func)
			if object == nil {
				continue
			}
			signature, _ := object.Type().(*types.Signature)
			if signature == nil || signature.Variadic() || signature.TypeParams() != nil && signature.TypeParams().Len() != 0 {
				continue
			}
			params := make([]*directHelperParameter, signature.Params().Len())
			hasHandle := false
			for ordinal := 0; ordinal < signature.Params().Len(); ordinal++ {
				parameter := signature.Params().At(ordinal)
				if isNetHandleType(parameter.Type()) {
					hasHandle = true
					params[ordinal] = &directHelperParameter{ordinal: ordinal, object: parameter, safe: true}
				}
			}
			if !hasHandle {
				continue
			}
			position := fset.Position(decl.Name.Pos())
			key := helperFunctionKey{scope: scope, packagePath: object.Pkg().Path(), file: name, offset: position.Offset}
			function := &directHelperFunction{key: key, decl: decl, info: info, object: object, params: params, validUses: true}
			analysis.functions = append(analysis.functions, function)
			analysis.byObject[object] = function
			analysis.byKey[key] = function
			analysis.counts.SlotsPerBody[key] = 0
		}
	}

	// The object-use inventory includes every source reference, not only calls
	// reached from an acquisition. Unsupported value uses invalidate the
	// candidate summary before any callsite is discharged.
	parentsByFile := make(map[string]map[ast.Node]ast.Node, len(fileNames))
	callerInventoryExceeded := false
	for _, name := range fileNames {
		file, info := files[name], infos[name]
		if file == nil || info == nil {
			continue
		}
		parents := helperParentMap(file)
		parentsByFile[name] = parents
		analysis.parents[name] = parents
		ast.Inspect(file, func(node ast.Node) bool {
			ident, ok := node.(*ast.Ident)
			if !ok {
				return true
			}
			functionObject, ok := info.Uses[ident].(*types.Func)
			if !ok {
				return true
			}
			function := analysis.byObject[functionObject]
			if function == nil {
				return true
			}
			position := fset.Position(ident.Pos())
			use := helperSourceUse{file: name, offset: position.Offset}
			function.allUses = append(function.allUses, use)
			analysis.counts.CallerUses++
			analysis.counts.Work++ // caller/object-use inventory classification
			if analysis.counts.CallerUses > maxHelperCallerUses {
				analysis.preflightFailures = append(analysis.preflightFailures, helperSummaryBudgetFailure{Counter: "caller inventory", Scope: scope, File: name, Offset: position.Offset, Count: maxHelperCallerUses + 1, Limit: maxHelperCallerUses})
				callerInventoryExceeded = true
				return false
			}
			parent := parents[ident]
			call, isCallee := parent.(*ast.CallExpr)
			if !isCallee || call.Fun != ident || hasGenericInstance(info, ident) {
				function.validUses = false
				function.coarseUses = append(function.coarseUses, DetectedCapability{File: name, Line: fset.Position(ident.Pos()).Line, Capability: "net:*:*", Evidence: "private network helper function value remains coarse"})
				return true
			}
			callPosition := fset.Position(call.Pos())
			helpCall := &directHelperCall{callee: function, call: call, info: info, file: name, offset: callPosition.Offset, argToParams: make(map[int]int)}
			for ordinal := range call.Args {
				if ordinal < len(function.params) && function.params[ordinal] != nil {
					helpCall.argToParams[ordinal] = ordinal
				}
			}
			analysis.counts.Callsites++
			analysis.counts.Work++ // direct helper callsite classification
			// A call belongs to a helper body only when the closest enclosing
			// function declaration is itself an eligible candidate.
			for ancestor := parent; ancestor != nil; ancestor = parents[ancestor] {
				if _, ok := ancestor.(*ast.FuncLit); ok {
					helpCall.inClosure = true
				}
				if _, ok := ancestor.(*ast.GoStmt); ok {
					helpCall.effectBoundary = true
				}
				if _, ok := ancestor.(*ast.DeferStmt); ok {
					helpCall.effectBoundary = true
				}
				if enclosing, ok := ancestor.(*ast.FuncDecl); ok {
					if enclosingInfo := infos[name]; enclosingInfo != nil {
						if callerObject, ok := enclosingInfo.Defs[enclosing.Name].(*types.Func); ok {
							helpCall.callerObject = callerObject
							helpCall.caller = analysis.byObject[callerObject]
						}
					}
					break
				}
			}
			if helpCall.inClosure || helpCall.effectBoundary {
				function.validUses = false
			}
			analysis.callSites = append(analysis.callSites, helpCall)
			return true
		})
		if callerInventoryExceeded {
			break
		}
	}
	if callerInventoryExceeded {
		return analysis
	}

	for _, function := range analysis.functions {
		analysis.summarizeFunction(function, parentsByFile[function.key.file])
	}
	analysis.computeParameterValidity()
	return analysis
}

func countHelperParameterSlots(params []*directHelperParameter) int {
	count := 0
	for _, parameter := range params {
		if parameter != nil {
			count++
		}
	}
	return count
}

func hasGenericInstance(info *types.Info, ident *ast.Ident) bool {
	if info == nil {
		return false
	}
	instance, ok := info.Instances[ident]
	return ok && instance.TypeArgs != nil && instance.TypeArgs.Len() != 0
}

func helperParentMap(file *ast.File) map[ast.Node]ast.Node {
	parents := make(map[ast.Node]ast.Node)
	stack := make([]ast.Node, 0, 64)
	ast.Inspect(file, func(node ast.Node) bool {
		if node == nil {
			if len(stack) != 0 {
				stack = stack[:len(stack)-1]
			}
			return false
		}
		if len(stack) != 0 {
			parents[node] = stack[len(stack)-1]
		}
		stack = append(stack, node)
		return true
	})
	return parents
}

func helperUseInsideDeferredOrClosure(node ast.Node, parents map[ast.Node]ast.Node) bool {
	for parent := parents[node]; parent != nil; parent = parents[parent] {
		switch parent.(type) {
		case *ast.FuncLit, *ast.GoStmt, *ast.DeferStmt:
			return true
		}
	}
	return false
}

func (analysis *directHelperAnalysis) summarizeFunction(function *directHelperFunction, parents map[ast.Node]ast.Node) {
	if function == nil || parents == nil {
		return
	}
	signature, _ := function.object.Type().(*types.Signature)
	if signature == nil {
		function.validUses = false
		return
	}
	parameterObjects := make(map[types.Object]*directHelperParameter)
	for _, parameter := range function.params {
		if parameter != nil {
			parameterObjects[parameter.object] = parameter
		}
	}
	ast.Inspect(function.decl.Body, func(node ast.Node) bool {
		ident, ok := node.(*ast.Ident)
		if !ok {
			return true
		}
		object := function.info.Uses[ident]
		parameter := parameterObjects[object]
		if parameter == nil {
			return true
		}
		position := analysis.fset.Position(ident.Pos())
		use := helperSourceUse{file: function.key.file, offset: position.Offset}
		if helperUseInsideDeferredOrClosure(ident, parents) {
			parameter.safe = false
			return true
		}
		parent := parents[ident]
		switch value := parent.(type) {
		case *ast.SelectorExpr:
			if value.X != ident {
				parameter.safe = false
				return true
			}
			call, ok := parents[value].(*ast.CallExpr)
			if !ok || call.Fun != value || function.info.Selections[value] == nil || !knownNetHandleMethod(value.Sel.Name) {
				parameter.safe = false
				return true
			}
			if value.Sel.Name == "Accept" && !isNetListenerType(parameter.object.Type()) {
				parameter.safe = false
				return true
			}
			parameter.uses = append(parameter.uses, use)
		case *ast.CallExpr:
			argumentOrdinal := helperCallArgument(value, ident)
			if argumentOrdinal < 0 {
				parameter.safe = false
				return true
			}
			calleeIdent, ok := value.Fun.(*ast.Ident)
			if !ok || hasGenericInstance(function.info, calleeIdent) {
				parameter.safe = false
				return true
			}
			calleeObject, _ := function.info.Uses[calleeIdent].(*types.Func)
			callee := analysis.byObject[calleeObject]
			if callee == nil || argumentOrdinal >= len(callee.params) || callee.params[argumentOrdinal] == nil {
				parameter.safe = false
				return true
			}
			parameter.uses = append(parameter.uses, use)
			callPosition := analysis.fset.Position(value.Pos())
			function.calls = append(function.calls, &directHelperCall{
				caller:      function,
				callee:      callee,
				call:        value,
				file:        function.key.file,
				offset:      callPosition.Offset,
				argToParams: map[int]int{parameter.ordinal: argumentOrdinal},
			})
		case *ast.ReturnStmt:
			resultOrdinal := helperReturnOrdinal(value, ident)
			if resultOrdinal < 0 || resultOrdinal >= signature.Results().Len() || !isNetHandleType(signature.Results().At(resultOrdinal).Type()) {
				parameter.safe = false
				return true
			}
			parameter.uses = append(parameter.uses, use)
			function.returns = append(function.returns, directHelperReturn{parameterOrdinal: parameter.ordinal, resultOrdinal: resultOrdinal, use: use})
		default:
			parameter.safe = false
		}
		return true
	})
	// A handle result that is not a direct return of a tracked input parameter
	// is outside A1, including an Accept result or a helper's own acquisition.
	for _, statement := range returnStatements(function.decl.Body) {
		for ordinal, expression := range statement.Results {
			if ordinal >= signature.Results().Len() || !isNetHandleType(signature.Results().At(ordinal).Type()) {
				continue
			}
			ident, ok := expression.(*ast.Ident)
			if !ok {
				function.invalidateHandleParameters()
				continue
			}
			object := function.info.Uses[ident]
			if parameterObjects[object] == nil {
				function.invalidateHandleParameters()
			}
		}
	}
}

func (function *directHelperFunction) invalidateHandleParameters() {
	for _, parameter := range function.params {
		if parameter != nil {
			parameter.safe = false
		}
	}
}

func helperCallArgument(call *ast.CallExpr, ident *ast.Ident) int {
	for ordinal, argument := range call.Args {
		if argument == ident {
			return ordinal
		}
	}
	return -1
}

func helperReturnOrdinal(statement *ast.ReturnStmt, ident *ast.Ident) int {
	for ordinal, result := range statement.Results {
		if result == ident {
			return ordinal
		}
	}
	return -1
}

func returnStatements(body *ast.BlockStmt) []*ast.ReturnStmt {
	var statements []*ast.ReturnStmt
	ast.Inspect(body, func(node ast.Node) bool {
		if statement, ok := node.(*ast.ReturnStmt); ok {
			statements = append(statements, statement)
		}
		return true
	})
	return statements
}

func (analysis *directHelperAnalysis) computeParameterValidity() {
	// A recursive component that forwards a tracked parameter cannot be
	// summarized by a finite one-summary-per-function substitution. Refuse all
	// parameter transfers in such a component instead of iterating to a fixed
	// point that could accidentally make it look complete.
	analysis.refuseRecursiveComponents()
	for _, function := range analysis.functions {
		if !function.validUses {
			function.invalidateHandleParameters()
		}
	}
	for changed := true; changed; {
		changed = false
		for _, function := range analysis.functions {
			for _, call := range function.calls {
				for callerOrdinal, calleeOrdinal := range call.argToParams {
					if callerOrdinal >= len(function.params) || calleeOrdinal >= len(call.callee.params) || function.params[callerOrdinal] == nil || call.callee.params[calleeOrdinal] == nil {
						continue
					}
					if !call.callee.params[calleeOrdinal].safe && function.params[callerOrdinal].safe {
						function.params[callerOrdinal].safe = false
						changed = true
					}
				}
			}
		}
	}
	for _, function := range analysis.functions {
		for _, call := range function.calls {
			for argumentOrdinal, calleeOrdinal := range call.argToParams {
				if argumentOrdinal < 0 || calleeOrdinal < 0 || calleeOrdinal >= len(call.callee.params) || call.callee.params[calleeOrdinal] == nil || !call.callee.params[calleeOrdinal].safe {
					function.params[argumentOrdinal].safe = false
				}
			}
		}
	}
}

func (analysis *directHelperAnalysis) refuseRecursiveComponents() {
	index := 0
	indices := make(map[*directHelperFunction]int)
	lowlink := make(map[*directHelperFunction]int)
	onStack := make(map[*directHelperFunction]bool)
	stack := make([]*directHelperFunction, 0, len(analysis.functions))
	var visit func(*directHelperFunction)
	visit = func(function *directHelperFunction) {
		index++
		indices[function], lowlink[function] = index, index
		stack = append(stack, function)
		onStack[function] = true
		seen := make(map[*directHelperFunction]bool)
		for _, call := range function.calls {
			callee := call.callee
			if callee == nil || seen[callee] {
				continue
			}
			seen[callee] = true
			if indices[callee] == 0 {
				visit(callee)
				if lowlink[callee] < lowlink[function] {
					lowlink[function] = lowlink[callee]
				}
			} else if onStack[callee] && indices[callee] < lowlink[function] {
				lowlink[function] = indices[callee]
			}
		}
		if lowlink[function] != indices[function] {
			return
		}
		component := make([]*directHelperFunction, 0, 1)
		for {
			last := stack[len(stack)-1]
			stack = stack[:len(stack)-1]
			onStack[last] = false
			component = append(component, last)
			if last == function {
				break
			}
		}
		cyclic := len(component) > 1
		if len(component) == 1 {
			for _, call := range component[0].calls {
				if call.callee == component[0] {
					cyclic = true
					break
				}
			}
		}
		if cyclic {
			for _, member := range component {
				member.invalidateHandleParameters()
			}
		}
	}
	for _, function := range analysis.functions {
		if indices[function] == 0 {
			visit(function)
		}
	}
}

func (analysis *directHelperAnalysis) computeBudgets(flow *helperOriginFlow) {
	analysis.counts = helperSummaryCounts{SlotsPerBody: make(map[helperFunctionKey]int)}
	analysis.budgetError = nil
	reachable := make(map[*directHelperFunction]bool)
	for _, function := range analysis.functions {
		for _, parameter := range function.params {
			if parameter != nil && parameter.safe && !flow.unknownParameters[parameter] && len(flow.objects[parameter.object]) != 0 {
				reachable[function] = true
				break
			}
		}
	}
	analysis.counts.Bodies = len(reachable)
	for function := range reachable {
		slots := helperTrackedSlots(function)
		analysis.counts.SlotsPerBody[function.key] = len(slots)
		ast.Inspect(function.decl.Body, func(node ast.Node) bool {
			if node != nil {
				analysis.counts.Work++
			}
			return true
		})
		ast.Inspect(function.decl.Body, func(node ast.Node) bool {
			ident, ok := node.(*ast.Ident)
			if !ok {
				return true
			}
			if object := function.info.Uses[ident]; slots[object] {
				analysis.counts.ObjectUses++
			}
			return true
		})
	}
	if analysis.contextCallerUseCounts != nil {
		for _, count := range analysis.contextCallerUseCounts {
			analysis.counts.CallerUses += count
		}
	} else {
		// Caller inventory entries include function-value uses, which are stored
		// on candidates even when they are not direct CallExprs.
		for _, function := range analysis.functions {
			analysis.counts.CallerUses += len(function.allUses)
		}
	}
	analysis.counts.Callsites = len(analysis.callSites)
	analysis.counts.Work += analysis.counts.CallerUses + analysis.counts.Callsites + analysis.counts.ObjectUses + len(flow.facts) + flow.tokenCreations + flow.transferWork
	analysis.counts.MaxHops = 0
	for _, byToken := range flow.depths {
		for _, depth := range byToken {
			if depth > analysis.counts.MaxHops {
				analysis.counts.MaxHops = depth
			}
		}
	}
	failureKey := helperFunctionKey{scope: analysis.scope}
	if len(analysis.functions) != 0 {
		ordered := append([]*directHelperFunction(nil), analysis.functions...)
		sort.Slice(ordered, func(i, j int) bool {
			if ordered[i].key.file != ordered[j].key.file {
				return ordered[i].key.file < ordered[j].key.file
			}
			return ordered[i].key.offset < ordered[j].key.offset
		})
		failureKey = ordered[0].key
	}
	fail := func(counter string, value, limit int, key helperFunctionKey) {
		if value > limit {
			analysis.budgetError = append(analysis.budgetError, helperSummaryBudgetFailure{Counter: counter, Scope: analysis.scope, File: key.file, Offset: key.offset, Count: value, Limit: limit})
		}
	}
	fail("summary bodies", analysis.counts.Bodies, maxHelperSummaryBodies, failureKey)
	fail("caller inventory", analysis.counts.CallerUses, maxHelperCallerUses, failureKey)
	fail("direct helper callsites", analysis.counts.Callsites, maxHelperDirectCallsites, failureKey)
	fail("tracked object uses", analysis.counts.ObjectUses, maxHelperTrackedObjectUses, failureKey)
	for key, count := range analysis.counts.SlotsPerBody {
		fail("tracked slots per body", count, maxHelperTrackedSlotsPerBody, key)
	}
	fail("forwarding hops", analysis.counts.MaxHops, maxHelperForwardingHops, failureKey)
	fail("transfer work", analysis.counts.Work, maxHelperTransferWork, failureKey)
	sort.Slice(analysis.budgetError, func(i, j int) bool {
		left, right := analysis.budgetError[i], analysis.budgetError[j]
		if left.Counter != right.Counter {
			return left.Counter < right.Counter
		}
		if left.Scope != right.Scope {
			return left.Scope < right.Scope
		}
		if left.File != right.File {
			return left.File < right.File
		}
		return left.Offset < right.Offset
	})
}

func helperTrackedSlots(function *directHelperFunction) map[types.Object]bool {
	slots := make(map[types.Object]bool)
	if function == nil || function.info == nil || function.decl == nil {
		return slots
	}
	ast.Inspect(function.decl, func(node ast.Node) bool {
		ident, ok := node.(*ast.Ident)
		if !ok {
			return true
		}
		object := function.info.Defs[ident]
		if object != nil && isNetHandleType(object.Type()) {
			slots[object] = true
		}
		return true
	})
	return slots
}

type helperDeclarationIdentity struct {
	packagePath string
	file        string
	offset      int
}

// crossScopeHelperUses emits a test-owned coarse finding for every internal
// test use of a production-private helper. This inventory is intentionally
// separate from the production and test token flows: it links declarations by
// physical source identity, never by a go/types object shared across checks.
type helperUseInventoryRecord struct {
	Context           string
	Owner             string
	File              string
	Offset            int
	Declaration       helperDeclarationIdentity
	DeclarationObject *types.Func
	UseObject         *types.Func
	Use               *ast.Ident
	DirectCall        bool
}

// crossScopeHelperUses inventories each typed context independently. Physical
// declaration identity links the production declaration across checks; the
// context-specific Func objects and all acquisition tokens remain separate.
func crossScopeHelperUses(prod, tests *sourceScope, contexts []netTypedContext) ([]DetectedCapability, []string) {
	var findings []DetectedCapability
	var errors []string
	declarations := make(map[helperDeclarationIdentity]*ast.FuncDecl)
	for name, file := range prod.files {
		for _, declaration := range file.Decls {
			function, ok := declaration.(*ast.FuncDecl)
			if !ok || function.Recv != nil || function.Body == nil || function.Name == nil || token.IsExported(function.Name.Name) {
				continue
			}
			position := prod.fset.Position(function.Name.Pos())
			declarations[helperDeclarationIdentity{packagePath: prod.module, file: name, offset: position.Offset}] = function
		}
	}
	if len(declarations) == 0 {
		return nil, nil
	}
	var inventory []helperUseInventoryRecord
	for _, context := range contexts {
		if context.name == "external-tests" {
			// A successfully type-checked external package can only bind its own
			// unexported declarations; spelling never links it to a prod object.
			continue
		}
		if !context.complete {
			if context.name == "internal-tests" {
				errors = append(errors, "internal test type context is incomplete; private helper inventory cannot be proven complete")
			}
			continue
		}
		objects := make(map[*types.Func]struct {
			identity   helperDeclarationIdentity
			declObject *types.Func
		})
		for identity, declaration := range declarations {
			info := context.infos[identity.file]
			if info == nil {
				if context.name == "internal-tests" {
					errors = append(errors, "internal test context is missing admitted production source information")
				}
				continue
			}
			object, _ := info.Defs[declaration.Name].(*types.Func)
			if object == nil {
				continue
			}
			// Filter to A1 candidates using the object from this checker only.
			signature, _ := object.Type().(*types.Signature)
			if signature == nil || signature.Variadic() || signature.TypeParams() != nil && signature.TypeParams().Len() != 0 {
				continue
			}
			hasHandle := false
			for index := 0; index < signature.Params().Len(); index++ {
				if isNetHandleType(signature.Params().At(index).Type()) {
					hasHandle = true
					break
				}
			}
			if hasHandle {
				objects[object] = struct {
					identity   helperDeclarationIdentity
					declObject *types.Func
				}{identity: identity, declObject: object}
			}
		}
		for name, file := range context.files {
			info := context.infos[name]
			if info == nil {
				if context.name == "internal-tests" {
					errors = append(errors, "internal test context is missing admitted source information")
				}
				continue
			}
			parents := helperParentMap(file)
			ast.Inspect(file, func(node ast.Node) bool {
				ident, ok := node.(*ast.Ident)
				if !ok {
					return true
				}
				object, _ := info.Uses[ident].(*types.Func)
				resolved, found := objects[object]
				if !found {
					return true
				}
				call, isCall := parents[ident].(*ast.CallExpr)
				direct := isCall && call.Fun == ident && !hasGenericInstance(info, ident)
				inventory = append(inventory, helperUseInventoryRecord{
					Context: context.name, Owner: context.owners[name], File: name,
					Offset: prod.fset.Position(ident.Pos()).Offset, Declaration: resolved.identity,
					DeclarationObject: resolved.declObject, UseObject: object, Use: ident, DirectCall: direct,
				})
				if context.name == "internal-tests" && context.owners[name] == "tests" {
					line := tests.fset.Position(ident.Pos()).Line
					evidence := "production-private helper call from internal tests remains coarse"
					if !direct {
						evidence = "production-private helper function value from internal tests remains coarse"
					}
					findings = append(findings, DetectedCapability{File: name, Line: line, Capability: "net:*:*", Evidence: evidence})
				}
				return true
			})
		}
	}
	sort.Slice(inventory, func(i, j int) bool {
		left, right := inventory[i], inventory[j]
		if left.Context != right.Context {
			return left.Context < right.Context
		}
		if left.Declaration.packagePath != right.Declaration.packagePath {
			return left.Declaration.packagePath < right.Declaration.packagePath
		}
		if left.Owner != right.Owner {
			return left.Owner < right.Owner
		}
		if left.File != right.File {
			return left.File < right.File
		}
		return left.Offset < right.Offset
	})
	prod.helperUseInventory = inventory
	tests.helperUseInventory = inventory
	sort.Slice(findings, func(i, j int) bool {
		if findings[i].File != findings[j].File {
			return findings[i].File < findings[j].File
		}
		if findings[i].Line != findings[j].Line {
			return findings[i].Line < findings[j].Line
		}
		return findings[i].Evidence < findings[j].Evidence
	})
	sort.Strings(errors)
	return findings, errors
}

func (analysis *directHelperAnalysis) mapCallOrigins(call *ast.CallExpr, info *types.Info, arguments []map[acquisitionToken]struct{}) []helperOriginFact {
	if analysis == nil || call == nil || info == nil {
		return nil
	}
	calleeIdent, ok := call.Fun.(*ast.Ident)
	if !ok || hasGenericInstance(info, calleeIdent) {
		return nil
	}
	calleeObject, _ := info.Uses[calleeIdent].(*types.Func)
	callee := analysis.byObject[calleeObject]
	if callee == nil || !callee.validUses {
		return nil
	}
	facts := make([]helperOriginFact, 0)
	for argumentOrdinal := range call.Args {
		if argumentOrdinal >= len(callee.params) || callee.params[argumentOrdinal] == nil || !callee.params[argumentOrdinal].safe || argumentOrdinal >= len(arguments) {
			continue
		}
		tokens := sortedAcquisitionTokens(arguments[argumentOrdinal])
		for _, origin := range tokens {
			if origin.scope != analysis.scope {
				continue
			}
			for _, use := range callee.params[argumentOrdinal].uses {
				matchedReturn := false
				for _, returned := range callee.returns {
					if returned.parameterOrdinal == argumentOrdinal && returned.use == use {
						facts = append(facts, helperOriginFact{Token: origin, Function: callee.key, ParameterOrdinal: argumentOrdinal, ResultOrdinal: returned.resultOrdinal, Use: use})
						matchedReturn = true
					}
				}
				if !matchedReturn {
					facts = append(facts, helperOriginFact{Token: origin, Function: callee.key, ParameterOrdinal: argumentOrdinal, ResultOrdinal: -1, Use: use})
				}
			}
		}
	}
	sortHelperOriginFacts(facts)
	return facts
}

func buildHelperOriginFlow(scope *sourceScope, infos map[string]*types.Info) *helperOriginFlow {
	analysis := analyzeDirectHelperSummaries(scope.name, scope.files, infos, scope.fset)
	if scope.name == "production" && scope.helperUseInventory != nil {
		analysis.contextCallerUseCounts = make(map[helperFunctionKey]int)
		for _, use := range scope.helperUseInventory {
			key := helperFunctionKey{scope: "production", packagePath: use.Declaration.packagePath, file: use.Declaration.file, offset: use.Declaration.offset}
			if analysis.byKey[key] != nil {
				analysis.contextCallerUseCounts[key]++
			}
		}
	}
	flow := &helperOriginFlow{
		analysis:          analysis,
		files:             scope.files,
		infos:             infos,
		objects:           make(map[types.Object]helperTokenSet),
		unknownObjects:    make(map[types.Object]bool),
		unknownParameters: make(map[*directHelperParameter]bool),
		supportedArgs:     make(map[*ast.CallExpr]map[int]bool),
		depths:            make(map[types.Object]map[acquisitionToken]int),
		resultSafe:        make(map[*ast.CallExpr]bool),
		callsiteByCall:    make(map[*ast.CallExpr]*directHelperCall),
		precisionAllowed:  true,
	}
	for _, callSite := range analysis.callSites {
		flow.callsiteByCall[callSite.call] = callSite
		flow.resultSafe[callSite.call] = helperCallResultUseSafe(callSite, scope, infos, analysis)
	}
	for _, function := range analysis.functions {
		flow.coarseFindings = append(flow.coarseFindings, function.coarseUses...)
	}
	if len(analysis.preflightFailures) != 0 {
		for _, failure := range analysis.preflightFailures {
			flow.errors = append(flow.errors, fmt.Sprintf("%s:%d: helper summary budget exceeded: %s count %d exceeds %d", failure.File, failure.Offset, failure.Counter, failure.Count, failure.Limit))
		}
		flow.budgetExceeded = true
		return flow
	}
	if scope.name == "production" {
		for _, context := range scope.typedContexts {
			if context.name == "internal-tests" && !context.complete {
				flow.precisionAllowed = false
			}
		}
	}
	// Start from exact recognized acquisitions and one-assignment local copies.
	assignments := make(map[types.Object][]ast.Expr)
	infosByObject := make(map[types.Object]*types.Info)
	filesByObject := make(map[types.Object]string)
	parameterObjects := make(map[types.Object]bool)
	for _, name := range sortedFileKeys(scope.files) {
		file, info := scope.files[name], infos[name]
		if file == nil || info == nil {
			continue
		}
		ast.Inspect(file, func(node ast.Node) bool {
			var fields *ast.FieldList
			switch value := node.(type) {
			case *ast.FuncDecl:
				fields = value.Type.Params
			case *ast.FuncLit:
				fields = value.Type.Params
			}
			if fields != nil {
				for _, field := range fields.List {
					for _, ident := range field.Names {
						if object := info.Defs[ident]; object != nil && isNetHandleType(object.Type()) {
							parameterObjects[object] = true
						}
					}
				}
			}
			return true
		})
	}
	for _, name := range sortedFileKeys(scope.files) {
		file, info := scope.files[name], infos[name]
		if file == nil || info == nil || isGeneratedCapabilityFile(name) {
			continue
		}
		parents := analysis.parents[name]
		ast.Inspect(file, func(node ast.Node) bool {
			if ident, ok := node.(*ast.Ident); ok && helperUseInsideDeferredOrClosure(ident, parents) {
				object := info.Uses[ident]
				if object == nil {
					object = info.Defs[ident]
				}
				if object != nil && isNetHandleType(object.Type()) {
					flow.unknownObjects[object] = true
					flow.coarseFindings = append(flow.coarseFindings, DetectedCapability{File: name, Line: scope.fset.Position(ident.Pos()).Line, Capability: "net:*:*", Evidence: "network handle use in closure or asynchronous boundary remains coarse"})
				}
			}
			switch value := node.(type) {
			case *ast.AssignStmt:
				for index, lhs := range value.Lhs {
					ident, ok := unparenthesizedIdent(lhs)
					if !ok {
						continue
					}
					object := info.Defs[ident]
					if object == nil {
						object = info.Uses[ident]
					}
					if object == nil || !isNetHandleType(object.Type()) {
						continue
					}
					if parameterObjects[object] {
						flow.unknownObjects[object] = true
					}
					infosByObject[object] = info
					filesByObject[object] = name
					var expression ast.Expr
					if len(value.Rhs) == 1 {
						expression = value.Rhs[0]
					} else if index < len(value.Rhs) {
						expression = value.Rhs[index]
					}
					if expression == nil {
						flow.unknownObjects[object] = true
					} else {
						assignments[object] = append(assignments[object], expression)
					}
				}
			case *ast.ValueSpec:
				for index, nameIdent := range value.Names {
					object := info.Defs[nameIdent]
					if object == nil || !isNetHandleType(object.Type()) {
						continue
					}
					infosByObject[object] = info
					filesByObject[object] = name
					if index >= len(value.Values) {
						flow.unknownObjects[object] = true
					} else {
						assignments[object] = append(assignments[object], value.Values[index])
					}
				}
			case *ast.RangeStmt:
				for _, destination := range []ast.Expr{value.Key, value.Value} {
					ident, ok := unparenthesizedIdent(destination)
					if !ok {
						continue
					}
					object := info.Uses[ident]
					if object == nil {
						object = info.Defs[ident]
					}
					if object != nil && isNetHandleType(object.Type()) {
						flow.unknownObjects[object] = true
					}
				}
			}
			return true
		})
		ast.Inspect(file, func(node ast.Node) bool {
			unary, ok := node.(*ast.UnaryExpr)
			if !ok || unary.Op != token.AND {
				return true
			}
			if ident, ok := unparenthesizedIdent(unary.X); ok {
				object := info.Uses[ident]
				if object != nil && isNetHandleType(object.Type()) {
					flow.unknownObjects[object] = true
				}
			}
			return true
		})
	}
	for object, values := range assignments {
		if len(values) != 1 || object.Pkg() != nil && object.Parent() == object.Pkg().Scope() {
			flow.unknownObjects[object] = true
		}
	}
	candidateParameters := make(map[types.Object]*directHelperParameter)
	for _, function := range analysis.functions {
		for _, parameter := range function.params {
			if parameter != nil {
				candidateParameters[parameter.object] = parameter
			}
		}
	}
	for _, name := range sortedFileKeys(scope.files) {
		file, info := scope.files[name], infos[name]
		if file == nil || info == nil {
			continue
		}
		markFields := func(fields *ast.FieldList, isParameter bool, candidate *directHelperFunction) {
			if fields == nil {
				return
			}
			for _, field := range fields.List {
				for _, ident := range field.Names {
					object := info.Defs[ident]
					if object == nil || !isNetHandleType(object.Type()) {
						continue
					}
					parameter := candidateParameters[object]
					if !isParameter || candidate == nil || parameter == nil || !parameter.safe || len(assignments[object]) != 0 {
						flow.unknownObjects[object] = true
					}
				}
			}
		}
		ast.Inspect(file, func(node ast.Node) bool {
			switch value := node.(type) {
			case *ast.FuncDecl:
				object, _ := info.Defs[value.Name].(*types.Func)
				markFields(value.Recv, false, nil)
				markFields(value.Type.Params, true, analysis.byObject[object])
				markFields(value.Type.Results, false, analysis.byObject[object])
			case *ast.FuncLit:
				markFields(value.Type.Params, false, nil)
				markFields(value.Type.Results, false, nil)
			}
			return true
		})
	}

	// A helper formal receives a finite set of complete origin tokens only if
	// every enumerated direct call supplies a known set. The identity is kept at
	// each object; the classifier later projects only the operation-compatible
	// property it needs.
	for _, function := range analysis.functions {
		for _, parameter := range function.params {
			if parameter != nil {
				flow.unknownParameters[parameter] = false
			}
		}
	}
	assignmentObjects := make([]types.Object, 0, len(assignments))
	for object := range assignments {
		assignmentObjects = append(assignmentObjects, object)
	}
	sort.Slice(assignmentObjects, func(i, j int) bool {
		left, right := assignmentObjects[i], assignmentObjects[j]
		if left.Pos() != right.Pos() {
			return left.Pos() < right.Pos()
		}
		return left.Name() < right.Name()
	})
	transferKnownOrigins := func() {
		for iteration := 0; iteration <= len(assignments)+len(analysis.callSites)+2; iteration++ {
			if flow.budgetExceeded {
				return
			}
			changed := false
			for _, object := range assignmentObjects {
				if flow.budgetExceeded {
					return
				}
				expressions := assignments[object]
				if flow.unknownObjects[object] || len(expressions) != 1 {
					continue
				}
				info := infosByObject[object]
				candidate := helperTokenSet{}
				valid := true
				for _, expression := range expressions {
					file := filesByObject[object]
					tokens := flow.tokensForExpr(expression, info, scope.name, file)
					if len(tokens) == 0 {
						valid = false
						break
					}
					for tokenValue := range tokens {
						candidate[tokenValue] = struct{}{}
					}
				}
				if valid && len(candidate) > 0 && flow.mergeTokens(object, candidate) {
					changed = true
				}
				if valid && len(candidate) > 0 {
					for tokenValue := range candidate {
						depth := flow.depthForExpr(expressions[0], info, tokenValue, scope.name, filesByObject[object])
						flow.setForwardingDepth(object, tokenValue, depth)
					}
				}
			}
			for _, callSite := range analysis.callSites {
				if flow.budgetExceeded {
					return
				}
				for argumentOrdinal, parameterOrdinal := range callSite.argToParams {
					if parameterOrdinal >= len(callSite.callee.params) || callSite.callee.params[parameterOrdinal] == nil || !callSite.callee.params[parameterOrdinal].safe || argumentOrdinal >= len(callSite.call.Args) {
						continue
					}
					if flow.unknownParameters[callSite.callee.params[parameterOrdinal]] {
						continue
					}
					info := callSite.info
					tokens := flow.tokensForExpr(callSite.call.Args[argumentOrdinal], info, scope.name, callSite.file)
					if len(tokens) == 0 {
						continue
					}
					parameter := callSite.callee.params[parameterOrdinal]
					if flow.mergeTokens(parameter.object, tokens) {
						changed = true
					}
					for tokenValue := range tokens {
						depth := flow.depthForExpr(callSite.call.Args[argumentOrdinal], info, tokenValue, scope.name, callSite.file) + 1
						flow.setForwardingDepth(parameter.object, tokenValue, depth)
					}
				}
				if callSite.caller != nil {
					continue
				}
				if flow.propagateHelperReturns(callSite) {
					changed = true
				}
			}
			if !changed {
				break
			}
		}
	}
	transferKnownOrigins()
	// Any unrecognized actual makes the formal unknown for the whole scope,
	// even when another callsite supplies a known acquisition. Recompute from
	// the source acquisitions with those formals blocked so no transient token
	// can discharge a nested helper edge.
	for _, callSite := range analysis.callSites {
		for argumentOrdinal, parameterOrdinal := range callSite.argToParams {
			if argumentOrdinal >= len(callSite.call.Args) || parameterOrdinal >= len(callSite.callee.params) || callSite.callee.params[parameterOrdinal] == nil {
				continue
			}
			if len(flow.tokensForExpr(callSite.call.Args[argumentOrdinal], callSite.info, scope.name, callSite.file)) == 0 {
				flow.unknownParameters[callSite.callee.params[parameterOrdinal]] = true
			}
		}
	}
	flow.objects = make(map[types.Object]helperTokenSet)
	flow.depths = make(map[types.Object]map[acquisitionToken]int)
	transferKnownOrigins()
	for _, callSite := range analysis.callSites {
		for _, parameterOrdinal := range callSite.argToParams {
			if parameterOrdinal < 0 || parameterOrdinal >= len(callSite.callee.params) || callSite.callee.params[parameterOrdinal] == nil {
				continue
			}
			parameter := callSite.callee.params[parameterOrdinal]
			if len(flow.tokensForExpr(callSite.call.Args[parameterOrdinal], callSite.info, scope.name, callSite.file)) == 0 {
				flow.unknownParameters[parameter] = true
			}
		}
		for argumentOrdinal, parameterOrdinal := range callSite.argToParams {
			if argumentOrdinal >= len(callSite.call.Args) || parameterOrdinal >= len(callSite.callee.params) || callSite.callee.params[parameterOrdinal] == nil {
				continue
			}
			for tokenValue := range flow.tokensForExpr(callSite.call.Args[argumentOrdinal], callSite.info, scope.name, callSite.file) {
				flow.markHelperCallSupported(callSite, argumentOrdinal, tokenValue)
			}
		}
	}
	projectedFactWork := 0
	for _, callSite := range analysis.callSites {
		for argumentOrdinal, parameterOrdinal := range callSite.argToParams {
			if argumentOrdinal >= len(callSite.call.Args) || parameterOrdinal >= len(callSite.callee.params) || callSite.callee.params[parameterOrdinal] == nil || !callSite.callee.params[parameterOrdinal].safe || !flow.resultSafe[callSite.call] {
				continue
			}
			tokens := flow.tokensForExpr(callSite.call.Args[argumentOrdinal], callSite.info, scope.name, callSite.file)
			uses := len(callSite.callee.params[parameterOrdinal].uses)
			projectedFactWork += len(tokens) * uses
			if flow.transferWork+projectedFactWork > maxHelperTransferWork {
				flow.transferWork = maxHelperTransferWork + 1
				flow.budgetExceeded = true
				break
			}
		}
		if flow.budgetExceeded {
			break
		}
	}
	factSet := make(map[helperOriginFact]struct{})
	if !flow.budgetExceeded {
		for _, callSite := range analysis.callSites {
			if !flow.resultSafe[callSite.call] {
				continue
			}
			arguments := make([]map[acquisitionToken]struct{}, len(callSite.call.Args))
			for ordinal, argument := range callSite.call.Args {
				arguments[ordinal] = make(map[acquisitionToken]struct{})
				for tokenValue := range flow.tokensForExpr(argument, callSite.info, scope.name, callSite.file) {
					arguments[ordinal][tokenValue] = struct{}{}
				}
			}
			for _, fact := range analysis.mapCallOrigins(callSite.call, callSite.info, arguments) {
				factSet[fact] = struct{}{}
			}
		}
	}
	flow.facts = make([]helperOriginFact, 0, len(factSet))
	for fact := range factSet {
		flow.facts = append(flow.facts, fact)
	}
	sortHelperOriginFacts(flow.facts)
	for _, function := range analysis.functions {
		for _, parameter := range function.params {
			if parameter == nil {
				continue
			}
			if len(flow.objects[parameter.object]) == 0 {
				flow.unknownParameters[parameter] = true
			}
		}
	}
	createdTokens := make(map[acquisitionToken]struct{})
	for _, name := range sortedFileKeys(scope.files) {
		file, info := scope.files[name], infos[name]
		if file == nil || info == nil || isGeneratedCapabilityFile(name) {
			continue
		}
		ast.Inspect(file, func(node ast.Node) bool {
			call, ok := node.(*ast.CallExpr)
			if !ok {
				return true
			}
			if tokenValue, ok := acquisitionTokenForCall(scope.name, name, call, info, scope.fset); ok {
				createdTokens[tokenValue] = struct{}{}
			}
			return true
		})
	}
	flow.tokenCreations = len(createdTokens)
	analysis.computeBudgets(flow)
	for _, failure := range analysis.budgetError {
		flow.errors = append(flow.errors, fmt.Sprintf("%s:%d: helper summary budget exceeded: %s count %d exceeds %d", failure.File, failure.Offset, failure.Counter, failure.Count, failure.Limit))
		flow.budgetExceeded = true
	}
	if flow.budgetExceeded || !flow.precisionAllowed {
		flow.supportedArgs = make(map[*ast.CallExpr]map[int]bool)
		flow.facts = nil
	}
	return flow
}

func sortedFileKeys(files map[string]*ast.File) []string {
	keys := make([]string, 0, len(files))
	for key := range files {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	return keys
}

func (flow *helperOriginFlow) tokensForExpr(expression ast.Expr, info *types.Info, scope, file string) helperTokenSet {
	if info == nil || expression == nil {
		return nil
	}
	for {
		paren, ok := expression.(*ast.ParenExpr)
		if !ok {
			break
		}
		expression = paren.X
	}
	if ident, ok := expression.(*ast.Ident); ok {
		object := info.Uses[ident]
		if object == nil {
			object = info.Defs[ident]
		}
		if flow.objectIsUnknown(object) {
			return nil
		}
		return flow.objects[object]
	}
	call, ok := expression.(*ast.CallExpr)
	if !ok {
		return nil
	}
	if tokenValue, ok := acquisitionTokenForCall(scope, file, call, info, flow.analysis.fset); ok {
		return helperTokenSet{tokenValue: {}}
	}
	calleeIdent, ok := call.Fun.(*ast.Ident)
	if !ok || hasGenericInstance(info, calleeIdent) {
		return nil
	}
	calleeObject, _ := info.Uses[calleeIdent].(*types.Func)
	callee := flow.analysis.byObject[calleeObject]
	if callee == nil || !callee.validUses {
		return nil
	}
	resultOrdinal := singleHandleResultOrdinal(callee.object)
	if resultOrdinal < 0 {
		return nil
	}
	result := helperTokenSet{}
	for _, returned := range callee.returns {
		if returned.resultOrdinal != resultOrdinal || returned.parameterOrdinal >= len(call.Args) {
			continue
		}
		for tokenValue := range flow.tokensForExpr(call.Args[returned.parameterOrdinal], info, scope, file) {
			result[tokenValue] = struct{}{}
		}
	}
	return result
}

func (flow *helperOriginFlow) depthForExpr(expression ast.Expr, info *types.Info, tokenValue acquisitionToken, scope, file string) int {
	if info == nil || expression == nil {
		return 0
	}
	for {
		paren, ok := expression.(*ast.ParenExpr)
		if !ok {
			break
		}
		expression = paren.X
	}
	if ident, ok := expression.(*ast.Ident); ok {
		object := info.Uses[ident]
		if object == nil {
			object = info.Defs[ident]
		}
		return flow.depths[object][tokenValue]
	}
	call, ok := expression.(*ast.CallExpr)
	if !ok {
		return 0
	}
	if _, acquisition := acquisitionTokenForCall(scope, file, call, info, flow.analysis.fset); acquisition {
		return 0
	}
	calleeIdent, ok := call.Fun.(*ast.Ident)
	if !ok {
		return 0
	}
	calleeObject, _ := info.Uses[calleeIdent].(*types.Func)
	callee := flow.analysis.byObject[calleeObject]
	if callee == nil {
		return 0
	}
	depth := 0
	for _, returned := range callee.returns {
		if returned.parameterOrdinal >= len(call.Args) {
			continue
		}
		candidate := flow.depthForExpr(call.Args[returned.parameterOrdinal], info, tokenValue, scope, file) + 2
		if candidate > depth {
			depth = candidate
		}
	}
	return depth
}

func acquisitionTokenForCall(scope, file string, call *ast.CallExpr, info *types.Info, fset *token.FileSet) (acquisitionToken, bool) {
	function, receiver, methodExpr := resolvedNetFunction(call.Fun, info)
	if function == nil || function.Pkg() == nil || function.Pkg().Path() != "net" || methodExpr || function.Name() == "Accept" {
		return acquisitionToken{}, false
	}
	signature, _ := function.Type().(*types.Signature)
	if signature == nil || signature.Results().Len() == 0 || !isNetHandleType(signature.Results().At(0).Type()) {
		return acquisitionToken{}, false
	}
	op, known := classifyNetCall(function, receiver, call, info, nil, fset.Position(call.Pos()).Line)
	if !known || op.cap == "" || (op.action != "connect" && op.action != "listen") {
		return acquisitionToken{}, false
	}
	parts := strings.SplitN(string(op.cap), ":", 3)
	if len(parts) != 3 {
		return acquisitionToken{}, false
	}
	return acquisitionToken{scope: scope, file: file, offset: fset.Position(call.Pos()).Offset, kind: netHandleKind(signature.Results().At(0).Type()), action: op.action, target: parts[2], resultOrdinal: 0}, true
}

func netHandleKind(t types.Type) string {
	if isNetListenerType(t) {
		return "listener"
	}
	if isNetHandleType(t) {
		return "connection"
	}
	return "unknown"
}

func singleHandleResultOrdinal(function *types.Func) int {
	signature, _ := function.Type().(*types.Signature)
	if signature == nil {
		return -1
	}
	found := -1
	for ordinal := 0; ordinal < signature.Results().Len(); ordinal++ {
		if isNetHandleType(signature.Results().At(ordinal).Type()) {
			if found != -1 {
				return -1
			}
			found = ordinal
		}
	}
	return found
}

func mergeHelperTokens(objects map[types.Object]helperTokenSet, object types.Object, incoming helperTokenSet) bool {
	if object == nil || len(incoming) == 0 {
		return false
	}
	current := objects[object]
	if current == nil {
		current = make(helperTokenSet)
		objects[object] = current
	}
	changed := false
	for tokenValue := range incoming {
		if _, exists := current[tokenValue]; !exists {
			current[tokenValue] = struct{}{}
			changed = true
		}
	}
	return changed
}

func (flow *helperOriginFlow) mergeTokens(object types.Object, incoming helperTokenSet) bool {
	if object == nil || len(incoming) == 0 || flow.budgetExceeded {
		return false
	}
	work := len(incoming)
	if flow.transferWork+work > maxHelperTransferWork {
		flow.transferWork = maxHelperTransferWork + 1
		flow.budgetExceeded = true
		return false
	}
	flow.transferWork += work
	return mergeHelperTokens(flow.objects, object, incoming)
}

func (flow *helperOriginFlow) markHelperCallSupported(callSite *directHelperCall, argumentOrdinal int, tokenValue acquisitionToken) {
	if callSite == nil || callSite.call == nil || callSite.callee == nil || tokenValue.scope != flow.analysis.scope || callSite.inClosure || callSite.effectBoundary || !callSite.callee.validUses {
		return
	}
	if callSite.callee == nil || argumentOrdinal >= len(callSite.callee.params) || callSite.callee.params[argumentOrdinal] == nil || !callSite.callee.params[argumentOrdinal].safe {
		return
	}
	if flow.unknownParameters[callSite.callee.params[argumentOrdinal]] {
		return
	}
	if !flow.resultSafe[callSite.call] {
		return
	}
	if flow.supportedArgs[callSite.call] == nil {
		flow.supportedArgs[callSite.call] = make(map[int]bool)
	}
	flow.supportedArgs[callSite.call][argumentOrdinal] = true
}

func helperCallResultUseSafe(callSite *directHelperCall, scope *sourceScope, infos map[string]*types.Info, analysis *directHelperAnalysis) bool {
	if callSite == nil || callSite.callee == nil || callSite.call == nil {
		return false
	}
	signature, _ := callSite.callee.object.Type().(*types.Signature)
	if signature == nil {
		return false
	}
	hasHandleResult := false
	for ordinal := 0; ordinal < signature.Results().Len(); ordinal++ {
		if isNetHandleType(signature.Results().At(ordinal).Type()) {
			hasHandleResult = true
		}
	}
	if !hasHandleResult {
		return true
	}
	parents := analysis.parents[callSite.file]
	var targets []ast.Expr
	switch parent := parents[callSite.call].(type) {
	case *ast.AssignStmt:
		if len(parent.Rhs) != 1 || parent.Rhs[0] != callSite.call {
			return false
		}
		targets = parent.Lhs
	case *ast.ValueSpec:
		if len(parent.Values) != 1 || parent.Values[0] != callSite.call {
			return false
		}
		for _, name := range parent.Names {
			targets = append(targets, name)
		}
	default:
		return false
	}
	info := callSite.info
	for ordinal := 0; ordinal < signature.Results().Len(); ordinal++ {
		if !isNetHandleType(signature.Results().At(ordinal).Type()) {
			continue
		}
		if ordinal >= len(targets) {
			return false
		}
		ident, ok := unparenthesizedIdent(targets[ordinal])
		if !ok || ident.Name == "_" {
			return false
		}
		object := info.Defs[ident]
		if object == nil {
			object = info.Uses[ident]
		}
		if object == nil || !isNetHandleType(object.Type()) || object.Parent() != nil && object.Parent() == object.Pkg().Scope() {
			return false
		}
		if callSite.file == "" {
			return false
		}
		// The result local must have one assignment and every read must be a
		// direct recognized network operation or a same-scope helper argument.
		writes := 0
		for fileName, file := range scope.files {
			fileInfo := infos[fileName]
			if fileInfo == nil {
				continue
			}
			ast.Inspect(file, func(node ast.Node) bool {
				switch value := node.(type) {
				case *ast.AssignStmt:
					for _, lhs := range value.Lhs {
						if lhsIdent, ok := unparenthesizedIdent(lhs); ok && helperObjectAt(fileInfo, lhsIdent) == object {
							writes++
						}
					}
				case *ast.ValueSpec:
					for _, lhsIdent := range value.Names {
						if helperObjectAt(fileInfo, lhsIdent) == object {
							writes++
						}
					}
				case *ast.IncDecStmt:
					if lhsIdent, ok := unparenthesizedIdent(value.X); ok && helperObjectAt(fileInfo, lhsIdent) == object {
						writes++
					}
				}
				return true
			})
		}
		if writes != 1 {
			return false
		}
		for fileName, file := range scope.files {
			fileInfo := infos[fileName]
			if fileInfo == nil {
				continue
			}
			parentsForFile := analysis.parents[fileName]
			readSafe := true
			ast.Inspect(file, func(node ast.Node) bool {
				ident, ok := node.(*ast.Ident)
				if !ok || fileInfo.Uses[ident] != object {
					return true
				}
				parent := parentsForFile[ident]
				switch value := parent.(type) {
				case *ast.SelectorExpr:
					call, ok := parentsForFile[value].(*ast.CallExpr)
					if !ok || call.Fun != value || !knownNetHandleMethod(value.Sel.Name) {
						readSafe = false
					}
				case *ast.CallExpr:
					if helperCallArgument(value, ident) < 0 {
						readSafe = false
						return true
					}
					calleeIdent, ok := value.Fun.(*ast.Ident)
					if !ok {
						readSafe = false
						return true
					}
					calleeObject, _ := fileInfo.Uses[calleeIdent].(*types.Func)
					callee := analysis.byObject[calleeObject]
					arg := helperCallArgument(value, ident)
					if callee == nil || arg < 0 || arg >= len(callee.params) || callee.params[arg] == nil || !callee.params[arg].safe {
						readSafe = false
					}
				default:
					readSafe = false
				}
				return true
			})
			if !readSafe {
				return false
			}
		}
	}
	return true
}

func helperObjectAt(info *types.Info, ident *ast.Ident) types.Object {
	if info == nil || ident == nil {
		return nil
	}
	if object := info.Defs[ident]; object != nil {
		return object
	}
	return info.Uses[ident]
}

func (flow *helperOriginFlow) propagateHelperReturns(callSite *directHelperCall) bool {
	if callSite == nil || callSite.call == nil || callSite.info == nil || !callSite.callee.validUses || !flow.resultSafe[callSite.call] {
		return false
	}
	parents := flow.analysis.parents[callSite.file]
	var assignment ast.Node
	for parent := parents[callSite.call]; parent != nil; parent = parents[parent] {
		switch parent.(type) {
		case *ast.AssignStmt, *ast.ValueSpec:
			assignment = parent
		case *ast.FuncDecl, *ast.FuncLit:
			parent = nil
		}
		if assignment != nil || parent == nil {
			break
		}
	}
	if assignment == nil {
		return false
	}
	var lhs []ast.Expr
	switch value := assignment.(type) {
	case *ast.AssignStmt:
		if len(value.Rhs) != 1 || value.Rhs[0] != callSite.call {
			return false
		}
		lhs = value.Lhs
	case *ast.ValueSpec:
		if len(value.Values) != 1 || value.Values[0] != callSite.call {
			return false
		}
		for _, name := range value.Names {
			lhs = append(lhs, name)
		}
	}
	changed := false
	for _, returned := range callSite.callee.returns {
		if returned.parameterOrdinal >= len(callSite.call.Args) || returned.resultOrdinal >= len(lhs) || !callSite.callee.params[returned.parameterOrdinal].safe {
			continue
		}
		target, ok := unparenthesizedIdent(lhs[returned.resultOrdinal])
		if !ok {
			continue
		}
		object := callSite.info.Defs[target]
		if object == nil {
			object = callSite.info.Uses[target]
		}
		if object == nil || !isNetHandleType(object.Type()) || flow.unknownObjects[object] {
			continue
		}
		tokens := flow.tokensForExpr(callSite.call.Args[returned.parameterOrdinal], callSite.info, flow.analysis.scope, callSite.file)
		if flow.mergeTokens(object, tokens) {
			changed = true
		}
		for tokenValue := range tokens {
			depth := flow.depthForExpr(callSite.call.Args[returned.parameterOrdinal], callSite.info, tokenValue, flow.analysis.scope, callSite.file) + 2
			flow.setForwardingDepth(object, tokenValue, depth)
		}
	}
	return changed
}

func (flow *helperOriginFlow) setForwardingDepth(object types.Object, tokenValue acquisitionToken, depth int) {
	if flow.depths[object] == nil {
		flow.depths[object] = make(map[acquisitionToken]int)
	}
	if depth > flow.depths[object][tokenValue] {
		flow.depths[object][tokenValue] = depth
	}
}

func (flow *helperOriginFlow) checkForwardingBudgets() {
	for object, tokens := range flow.objects {
		for tokenValue := range tokens {
			if flow.depths[object][tokenValue] > maxHelperForwardingHops {
				flow.errors = append(flow.errors, fmt.Sprintf("%s:%d: helper summary budget exceeded: forwarding hops > %d", tokenValue.file, tokenValue.offset, maxHelperForwardingHops))
			}
		}
	}
}

func (flow *helperOriginFlow) objectIsUnknown(object types.Object) bool {
	if flow.unknownObjects[object] {
		return true
	}
	for parameter, unknown := range flow.unknownParameters {
		if unknown && parameter != nil && parameter.object == object {
			return true
		}
	}
	return false
}

func sortedAcquisitionTokens(tokens map[acquisitionToken]struct{}) []acquisitionToken {
	out := make([]acquisitionToken, 0, len(tokens))
	for origin := range tokens {
		out = append(out, origin)
	}
	sort.Slice(out, func(i, j int) bool { return acquisitionTokenLess(out[i], out[j]) })
	return out
}

func acquisitionTokenLess(left, right acquisitionToken) bool {
	if left.scope != right.scope {
		return left.scope < right.scope
	}
	if left.file != right.file {
		return left.file < right.file
	}
	if left.offset != right.offset {
		return left.offset < right.offset
	}
	if left.kind != right.kind {
		return left.kind < right.kind
	}
	if left.action != right.action {
		return left.action < right.action
	}
	if left.target != right.target {
		return left.target < right.target
	}
	return left.resultOrdinal < right.resultOrdinal
}

func sortHelperOriginFacts(facts []helperOriginFact) {
	sort.Slice(facts, func(i, j int) bool {
		left, right := facts[i], facts[j]
		if acquisitionTokenLess(left.Token, right.Token) {
			return true
		}
		if acquisitionTokenLess(right.Token, left.Token) {
			return false
		}
		if left.Function.file != right.Function.file {
			return left.Function.file < right.Function.file
		}
		if left.Function.packagePath != right.Function.packagePath {
			return left.Function.packagePath < right.Function.packagePath
		}
		if left.Function.offset != right.Function.offset {
			return left.Function.offset < right.Function.offset
		}
		if left.ParameterOrdinal != right.ParameterOrdinal {
			return left.ParameterOrdinal < right.ParameterOrdinal
		}
		if left.ResultOrdinal != right.ResultOrdinal {
			return left.ResultOrdinal < right.ResultOrdinal
		}
		if left.Use.file != right.Use.file {
			return left.Use.file < right.Use.file
		}
		return left.Use.offset < right.Use.offset
	})
}
