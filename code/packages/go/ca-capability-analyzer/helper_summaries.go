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
	maxHelperDirectGraphWork     = 4096
	maxHelperOriginStateEntries  = 65536
	maxHelperResultOccurrences   = 65536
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
	scope                      string
	fset                       *token.FileSet
	functions                  []*directHelperFunction
	sourceFunctions            []*types.Func
	sourceFunctionSet          map[*types.Func]bool
	sourceDeclByObject         map[*types.Func]*ast.FuncDecl
	sourceInfoByObject         map[*types.Func]*types.Info
	sourceFileByObject         map[*types.Func]string
	directCallEdges            []directSourceCallEdge
	directGraphComplete        bool
	callSites                  []*directHelperCall
	byObject                   map[*types.Func]*directHelperFunction
	byKey                      map[helperFunctionKey]*directHelperFunction
	parents                    map[string]map[ast.Node]ast.Node
	counts                     helperSummaryCounts
	budgetError                []helperSummaryBudgetFailure
	preflightFailures          []helperSummaryBudgetFailure
	contextCallerUseCounts     map[helperFunctionKey]int
	ownerLedger                *helperOwnerLedger
	ownerContributionsAdmitted bool
	inventoryPrecharged        bool
	localLimits                helperAnalysisLimits
}

type directSourceCallEdge struct {
	caller *types.Func
	callee *types.Func
}

type directCallGraphLimitExceeded struct{}

type helperTokenSet map[acquisitionToken]struct{}

type helperOriginSlotFact struct {
	Object types.Object
	Token  acquisitionToken
}

type helperObjectOccurrence struct {
	file    string
	context string
	role    string
	ident   *ast.Ident
	info    *types.Info
}

type helperObjectOccurrences struct {
	reads                  map[types.Object][]helperObjectOccurrence
	writes                 map[types.Object]int
	count                  int
	tokenCreations         int
	tokenCreationsExceeded bool
	tokenCreationFile      string
	tokenCreationPos       token.Pos
	resultOccurrenceError  *helperObjectOccurrence
}

type helperAnalysisLimits struct {
	originStateEntries  int
	resultOccurrences   int
	trackedSlotsPerBody int
	forwardingHops      int
}

type helperScopeBudgets struct {
	limits                    helperAnalysisLimits
	originStateCount          int
	resultOccurrenceCount     int
	originStateAttempted      int
	resultOccurrenceAttempted int
	originStateRefusal        string
	resultOccurrenceRefusal   string
}

func newHelperScopeBudgets(limits helperAnalysisLimits) *helperScopeBudgets {
	if limits.trackedSlotsPerBody <= 0 {
		limits.trackedSlotsPerBody = maxHelperTrackedSlotsPerBody
	}
	if limits.forwardingHops <= 0 {
		limits.forwardingHops = maxHelperForwardingHops
	}
	return &helperScopeBudgets{limits: limits}
}

func (budget *helperScopeBudgets) admitResultOccurrence() bool {
	if budget == nil {
		return false
	}
	if budget.resultOccurrenceRefusal != "" || budget.resultOccurrenceCount >= budget.limits.resultOccurrences {
		if budget.resultOccurrenceAttempted == 0 {
			budget.resultOccurrenceAttempted = budget.resultOccurrenceCount + 1
		}
		return false
	}
	budget.resultOccurrenceCount++
	return true
}

// firstHelperBudgetCrossing reports the first logical count that exceeds a
// valid limit. For an admitted count followed by a refused batch, this is
// limit+1 even when the refused batch contains several items. Saturation only
// applies at MaxInt, where no representable int can express limit+1.
func firstHelperBudgetCrossing(count, limit int) int {
	maxInt := int(^uint(0) >> 1)
	if count >= 0 && limit >= 0 && count <= limit {
		if limit == maxInt {
			return maxInt
		}
		return limit + 1
	}
	if count >= maxInt {
		return maxInt
	}
	return count + 1
}

func (budget *helperScopeBudgets) admitOriginStateBatch(count int) bool {
	if budget == nil {
		return false
	}
	if budget.originStateRefusal != "" || count < 0 || budget.originStateCount < 0 || budget.originStateCount > budget.limits.originStateEntries || count > budget.limits.originStateEntries-budget.originStateCount {
		if budget.originStateAttempted == 0 {
			budget.originStateAttempted = firstHelperBudgetCrossing(budget.originStateCount, budget.limits.originStateEntries)
		}
		return false
	}
	budget.originStateCount += count
	return true
}

func (budget *helperScopeBudgets) errors() []string {
	if budget == nil {
		return nil
	}
	var errors []string
	if budget.originStateRefusal != "" {
		errors = append(errors, budget.originStateRefusal)
	}
	if budget.resultOccurrenceRefusal != "" {
		errors = append(errors, budget.resultOccurrenceRefusal)
	}
	return errors
}

type helperExpressionSlot struct {
	expression    ast.Expr
	resultOrdinal int
}

type helperOriginFlow struct {
	analysis           *directHelperAnalysis
	files              map[string]*ast.File
	infos              map[string]*types.Info
	typedContexts      map[string]string
	sourceKeys         map[*token.File]string
	objects            map[types.Object]helperTokenSet
	unknownObjects     map[types.Object]bool
	unknownParameters  map[*directHelperParameter]bool
	supportedArgs      map[*ast.CallExpr]map[int]bool
	depths             map[types.Object]map[acquisitionToken]int
	resultSafe         map[*ast.CallExpr]bool
	callsiteByCall     map[*ast.CallExpr]*directHelperCall
	facts              []helperOriginFact
	tokenCreations     int
	transferWork       int
	budgetExceeded     bool
	precisionAllowed   bool
	errors             []string
	coarseFindings     []DetectedCapability
	originsByUse       map[helperSourceUse]handleOrigin
	workFacts          map[helperOriginSlotFact]bool
	certifiedObjects   map[types.Object]bool
	budgetFailure      *helperSummaryBudgetFailure
	originStateRefused bool
	scopeBudgets       *helperScopeBudgets
	reportBudgetErrors bool
}

// analyzeDirectHelperSummaries inventories every typed function-object use in
// this source context before it permits a same-scope direct helper summary.
// It intentionally analyzes only private, non-generic, non-variadic free
// functions with source bodies.
func analyzeDirectHelperSummaries(scope string, files map[string]*ast.File, infos map[string]*types.Info, fset *token.FileSet) *directHelperAnalysis {
	return analyzeDirectHelperSummariesOwned(scope, files, infos, fset, nil, false, scope)
}

func analyzeDirectHelperSummariesOwned(scope string, files map[string]*ast.File, infos map[string]*types.Info, fset *token.FileSet, ownerLedger *helperOwnerLedger, inventoryPrecharged bool, checkerContext string) *directHelperAnalysis {
	analysis := &directHelperAnalysis{
		scope:               scope,
		fset:                fset,
		byObject:            make(map[*types.Func]*directHelperFunction),
		byKey:               make(map[helperFunctionKey]*directHelperFunction),
		parents:             make(map[string]map[ast.Node]ast.Node),
		sourceFunctionSet:   make(map[*types.Func]bool),
		sourceDeclByObject:  make(map[*types.Func]*ast.FuncDecl),
		sourceInfoByObject:  make(map[*types.Func]*types.Info),
		sourceFileByObject:  make(map[*types.Func]string),
		directGraphComplete: true,
		counts:              helperSummaryCounts{SlotsPerBody: make(map[helperFunctionKey]int)},
	}
	analysis.ownerLedger = ownerLedger
	analysis.inventoryPrecharged = inventoryPrecharged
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
			if !ok || decl.Body == nil || decl.Name == nil {
				continue
			}
			object, _ := info.Defs[decl.Name].(*types.Func)
			if object == nil {
				continue
			}
			analysis.sourceFunctions = append(analysis.sourceFunctions, object)
			analysis.sourceFunctionSet[object] = true
			analysis.sourceDeclByObject[object] = decl
			analysis.sourceInfoByObject[object] = info
			analysis.sourceFileByObject[object] = name
			if decl.Recv != nil || token.IsExported(decl.Name.Name) {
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
	if len(analysis.functions) == 0 {
		return analysis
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
			parent := parents[ident]
			call, isCallee := parent.(*ast.CallExpr)
			function := analysis.byObject[functionObject]
			if function == nil {
				return true
			}
			position := fset.Position(ident.Pos())
			use := helperSourceUse{file: name, offset: position.Offset}
			inventoryAdmitted := true
			if analysis.ownerLedger != nil && !analysis.inventoryPrecharged {
				inventoryKey := ownerSourceKey(analysis.ownerLedger.owner, checkerContext, function.key.packagePath, name, position.Offset, fmt.Sprintf("%s:%d", function.key.file, function.key.offset))
				if !analysis.ownerLedger.admit("inventory references", inventoryKey, name, position.Offset) {
					inventoryAdmitted = false
					function.validUses = false
				}
				if !analysis.ownerLedger.admit("transfer work", inventoryKey+"\x00inventory", name, position.Offset) {
					inventoryAdmitted = false
					function.validUses = false
				}
			}
			analysis.counts.CallerUses++
			analysis.counts.Work++ // caller/object-use inventory classification
			overLimit := analysis.counts.CallerUses > maxHelperCallerUses
			if overLimit && analysis.ownerLedger == nil && !callerInventoryExceeded {
				analysis.preflightFailures = append(analysis.preflightFailures, helperSummaryBudgetFailure{Counter: "caller inventory", Scope: scope, File: name, Offset: position.Offset, Count: maxHelperCallerUses + 1, Limit: maxHelperCallerUses})
				callerInventoryExceeded = true
			}
			if !isCallee || call.Fun != ident || hasGenericInstance(info, ident) {
				function.validUses = false
				function.coarseUses = append(function.coarseUses, DetectedCapability{File: name, Line: fset.Position(ident.Pos()).Line, Capability: "net:*:*", Evidence: "private network helper function value remains coarse", source: physicalSourcePosition(name, fset, ident.Pos())})
				if !overLimit && inventoryAdmitted {
					function.allUses = append(function.allUses, use)
				}
				return true
			}
			if overLimit && analysis.ownerLedger == nil {
				return true
			}
			if inventoryAdmitted {
				function.allUses = append(function.allUses, use)
			}
			callPosition := fset.Position(call.Pos())
			if analysis.ownerLedger != nil {
				callKey := ownerSourceKey(analysis.ownerLedger.owner, scope, function.key.packagePath, name, callPosition.Offset, fmt.Sprintf("callee:%s:%s:%d", function.key.packagePath, function.key.file, function.key.offset))
				admittedCall := analysis.ownerLedger.admit("eligible direct calls", callKey, name, callPosition.Offset)
				admittedWork := analysis.ownerLedger.admit("transfer work", callKey+"\x00call", name, callPosition.Offset)
				if !inventoryAdmitted || !admittedCall || !admittedWork {
					function.validUses = false
					return true
				}
			}
			bindings, supportedArguments := helperCallArgumentMap(call, info, function)
			helpCall := &directHelperCall{callee: function, call: call, info: info, file: name, offset: callPosition.Offset, argToParams: bindings}
			if !supportedArguments {
				function.validUses = false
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
	}
	if callerInventoryExceeded {
		return analysis
	}
	if len(analysis.callSites) != 0 {
		analysis.collectDirectCallGraph()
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

func (analysis *directHelperAnalysis) collectDirectCallGraph() {
	seenFunctions := make(map[*types.Func]bool)
	seenEdges := make(map[directSourceCallEdge]bool)
	queue := make([]*types.Func, 0, len(analysis.functions))
	for _, function := range analysis.functions {
		if function != nil && function.object != nil && !seenFunctions[function.object] {
			seenFunctions[function.object] = true
			queue = append(queue, function.object)
		}
	}
	work := 0
	for cursor := 0; cursor < len(queue); cursor++ {
		caller := queue[cursor]
		decl, info := analysis.sourceDeclByObject[caller], analysis.sourceInfoByObject[caller]
		if decl == nil || decl.Body == nil || info == nil {
			continue
		}
		file := analysis.sourceFileByObject[caller]
		func() {
			defer func() {
				if recovered := recover(); recovered != nil {
					if _, limit := recovered.(directCallGraphLimitExceeded); !limit {
						panic(recovered)
					}
				}
			}()
			ast.Inspect(decl.Body, func(node ast.Node) bool {
				call, ok := node.(*ast.CallExpr)
				if !ok {
					return true
				}
				callee := directSourceCallee(call, info)
				if callee == nil || !analysis.sourceFunctionSet[callee] {
					return true
				}
				work++
				if work > maxHelperDirectGraphWork {
					if analysis.directGraphComplete {
						analysis.directGraphComplete = false
						position := analysis.fset.Position(call.Pos())
						analysis.preflightFailures = append(analysis.preflightFailures, helperSummaryBudgetFailure{Counter: "direct helper graph work", Scope: analysis.scope, File: file, Offset: position.Offset, Count: work, Limit: maxHelperDirectGraphWork})
					}
					panic(directCallGraphLimitExceeded{})
				}
				edge := directSourceCallEdge{caller: caller, callee: callee}
				if !seenEdges[edge] {
					seenEdges[edge] = true
					analysis.directCallEdges = append(analysis.directCallEdges, edge)
				}
				if !seenFunctions[callee] {
					seenFunctions[callee] = true
					queue = append(queue, callee)
				}
				return true
			})
		}()
		if !analysis.directGraphComplete {
			return
		}
	}
}

func directSourceCallee(call *ast.CallExpr, info *types.Info) *types.Func {
	if call == nil || info == nil {
		return nil
	}
	return directSourceFunction(call.Fun, info)
}

func directSourceFunction(expression ast.Expr, info *types.Info) *types.Func {
	if expression == nil || info == nil {
		return nil
	}
	for {
		paren, ok := expression.(*ast.ParenExpr)
		if !ok {
			break
		}
		expression = paren.X
	}
	switch function := expression.(type) {
	case *ast.Ident:
		callee, _ := info.Uses[function].(*types.Func)
		return sourceFunctionOrigin(callee)
	case *ast.SelectorExpr:
		if selection := info.Selections[function]; selection != nil {
			callee, _ := selection.Obj().(*types.Func)
			return sourceFunctionOrigin(callee)
		}
		callee, _ := info.Uses[function.Sel].(*types.Func)
		return sourceFunctionOrigin(callee)
	case *ast.IndexExpr:
		return directSourceFunction(function.X, info)
	case *ast.IndexListExpr:
		return directSourceFunction(function.X, info)
	default:
		return nil
	}
}

func sourceFunctionOrigin(function *types.Func) *types.Func {
	if function == nil {
		return nil
	}
	return function.Origin()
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
			bindings, supportedArguments := helperCallArgumentMap(value, function.info, callee)
			calleeOrdinal, mapped := bindings[argumentOrdinal]
			if !supportedArguments || !mapped || calleeOrdinal >= len(callee.params) || callee.params[calleeOrdinal] == nil {
				parameter.safe = false
				function.validUses = false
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
				argToParams: map[int]int{parameter.ordinal: calleeOrdinal},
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
		if len(statement.Results) == 0 {
			for ordinal := 0; ordinal < signature.Results().Len(); ordinal++ {
				if isNetHandleType(signature.Results().At(ordinal).Type()) {
					function.invalidateHandleParameters()
					break
				}
			}
			continue
		}
		if len(statement.Results) == 1 {
			if tuple, ok := function.info.TypeOf(statement.Results[0]).(*types.Tuple); ok {
				for resultOrdinal := 0; resultOrdinal < signature.Results().Len(); resultOrdinal++ {
					if resultOrdinal < tuple.Len() && isNetHandleType(signature.Results().At(resultOrdinal).Type()) {
						// A tuple-valued expression contributes to its declared
						// result slots. Until those tuple origins are modeled as a
						// complete certificate, keep handle-bearing alternatives
						// coarse instead of shifting them to expression ordinal 0.
						function.invalidateHandleParameters()
						break
					}
				}
				continue
			}
		}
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

func helperAssignmentSource(values []ast.Expr, resultOrdinal int, info *types.Info) (helperExpressionSlot, bool) {
	if info == nil || resultOrdinal < 0 {
		return helperExpressionSlot{}, false
	}
	if len(values) == 1 {
		if tuple, ok := info.TypeOf(values[0]).(*types.Tuple); ok {
			if resultOrdinal >= tuple.Len() {
				return helperExpressionSlot{}, false
			}
			return helperExpressionSlot{expression: values[0], resultOrdinal: resultOrdinal}, true
		}
	}
	if resultOrdinal >= len(values) {
		return helperExpressionSlot{}, false
	}
	return helperExpressionSlot{expression: values[resultOrdinal], resultOrdinal: -1}, true
}

func returnStatements(body *ast.BlockStmt) []*ast.ReturnStmt {
	var statements []*ast.ReturnStmt
	ast.Inspect(body, func(node ast.Node) bool {
		if _, nestedFunction := node.(*ast.FuncLit); nestedFunction {
			return false
		}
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
				for _, callerOrdinal := range sortedArgumentOrdinals(call.argToParams) {
					calleeOrdinal := call.argToParams[callerOrdinal]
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
			for _, argumentOrdinal := range sortedArgumentOrdinals(call.argToParams) {
				calleeOrdinal := call.argToParams[argumentOrdinal]
				if argumentOrdinal < 0 || calleeOrdinal < 0 || calleeOrdinal >= len(call.callee.params) || call.callee.params[calleeOrdinal] == nil || !call.callee.params[calleeOrdinal].safe {
					function.params[argumentOrdinal].safe = false
				}
			}
		}
	}
}

func (analysis *directHelperAnalysis) refuseRecursiveComponents() {
	if len(analysis.functions) == 0 || len(analysis.callSites) == 0 {
		return
	}
	index := 0
	indices := make(map[*types.Func]int)
	lowlink := make(map[*types.Func]int)
	onStack := make(map[*types.Func]bool)
	stack := make([]*types.Func, 0, len(analysis.sourceFunctions))
	callsByCaller := make(map[*types.Func][]*types.Func)
	for _, edge := range analysis.directCallEdges {
		if edge.caller != nil && edge.callee != nil {
			callsByCaller[edge.caller] = append(callsByCaller[edge.caller], edge.callee)
		}
	}
	var visit func(*types.Func)
	visit = func(function *types.Func) {
		index++
		indices[function], lowlink[function] = index, index
		stack = append(stack, function)
		onStack[function] = true
		for _, callee := range callsByCaller[function] {
			if callee == nil {
				continue
			}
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
		component := make([]*types.Func, 0, 1)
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
			for _, callee := range callsByCaller[component[0]] {
				if callee == component[0] {
					cyclic = true
					break
				}
			}
		}
		if cyclic {
			for _, member := range component {
				if helper := analysis.byObject[member]; helper != nil {
					helper.invalidateHandleParameters()
				}
			}
		}
	}
	if !analysis.directGraphComplete {
		for _, function := range analysis.functions {
			function.invalidateHandleParameters()
		}
		return
	}
	for _, function := range analysis.sourceFunctions {
		if indices[function] == 0 {
			visit(function)
		}
	}
}

func (analysis *directHelperAnalysis) computeBudgets(flow *helperOriginFlow) {
	analysis.counts = helperSummaryCounts{SlotsPerBody: make(map[helperFunctionKey]int)}
	analysis.budgetError = append([]helperSummaryBudgetFailure(nil), analysis.preflightFailures...)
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
	orderedReachable := make([]*directHelperFunction, 0, len(reachable))
	for function := range reachable {
		orderedReachable = append(orderedReachable, function)
	}
	sort.Slice(orderedReachable, func(i, j int) bool {
		a, b := orderedReachable[i].key, orderedReachable[j].key
		if a.packagePath != b.packagePath {
			return a.packagePath < b.packagePath
		}
		if cleanOwnerPath(a.file) != cleanOwnerPath(b.file) {
			return cleanOwnerPath(a.file) < cleanOwnerPath(b.file)
		}
		return a.offset < b.offset
	})
	for _, function := range orderedReachable {
		slots := helperTrackedSlots(function)
		analysis.counts.SlotsPerBody[function.key] = len(slots)
		bodyKey := ""
		if analysis.ownerLedger != nil {
			bodyKey = ownerSourceKey(analysis.ownerLedger.owner, "body", function.key.packagePath, function.key.file, function.key.offset, "entered")
		}
		if !analysis.ownerContributionsAdmitted && analysis.ownerLedger != nil {
			analysis.ownerLedger.admit("entered reachable bodies", bodyKey, function.key.file, function.key.offset)
		}
		ordinal := 0
		ast.Inspect(function.decl.Body, func(node ast.Node) bool {
			if node != nil {
				analysis.counts.Work++
				if !analysis.ownerContributionsAdmitted && analysis.ownerLedger != nil {
					file := function.key.file
					offset := analysis.fset.PositionFor(node.Pos(), false).Offset
					key := bodyKey + fmt.Sprintf("\x00ast:%d", ordinal)
					analysis.ownerLedger.admit("transfer work", key, file, offset)
					ordinal++
				}
			}
			if ident, ok := node.(*ast.Ident); ok {
				if object := function.info.Uses[ident]; slots[object] {
					analysis.counts.ObjectUses++
					if !analysis.ownerContributionsAdmitted && analysis.ownerLedger != nil {
						position := analysis.fset.PositionFor(ident.Pos(), false)
						objectPos := analysis.fset.PositionFor(object.Pos(), false)
						objectID := fmt.Sprintf("%s:%s:%d:%s", function.key.packagePath, cleanOwnerPath(function.key.file), objectPos.Offset, object.Name())
						key := ownerSourceKey(analysis.ownerLedger.owner, "tracked-use", function.key.packagePath, function.key.file, position.Offset, objectID)
						analysis.ownerLedger.admit("tracked object uses", key, function.key.file, position.Offset)
						analysis.ownerLedger.admit("transfer work", key+"\x00tracked", function.key.file, position.Offset)
					}
				}
			}
			return true
		})
	}
	analysis.ownerContributionsAdmitted = true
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
	analysis.counts.Work += analysis.counts.CallerUses + analysis.counts.Callsites + analysis.counts.ObjectUses + len(flow.facts) + flow.tokenCreations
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
	if analysis.ownerLedger == nil {
		fail("summary bodies", analysis.counts.Bodies, maxHelperSummaryBodies, failureKey)
		fail("caller inventory", analysis.counts.CallerUses, maxHelperCallerUses, failureKey)
		fail("direct helper callsites", analysis.counts.Callsites, maxHelperDirectCallsites, failureKey)
		fail("tracked object uses", analysis.counts.ObjectUses, maxHelperTrackedObjectUses, failureKey)
	}
	slotLimit := analysis.localLimits.trackedSlotsPerBody
	if slotLimit <= 0 {
		slotLimit = maxHelperTrackedSlotsPerBody
	}
	orderedSlotKeys := make([]helperFunctionKey, 0, len(analysis.counts.SlotsPerBody))
	for key := range analysis.counts.SlotsPerBody {
		orderedSlotKeys = append(orderedSlotKeys, key)
	}
	sort.Slice(orderedSlotKeys, func(i, j int) bool {
		if orderedSlotKeys[i].file != orderedSlotKeys[j].file {
			return orderedSlotKeys[i].file < orderedSlotKeys[j].file
		}
		return orderedSlotKeys[i].offset < orderedSlotKeys[j].offset
	})
	for _, key := range orderedSlotKeys {
		fail("tracked slots per body", analysis.counts.SlotsPerBody[key], slotLimit, key)
	}
	hopLimit := analysis.localLimits.forwardingHops
	if hopLimit <= 0 {
		hopLimit = maxHelperForwardingHops
	}
	fail("forwarding hops", analysis.counts.MaxHops, hopLimit, failureKey)
	if analysis.ownerLedger == nil {
		fail("transfer work", analysis.counts.Work, maxHelperTransferWork, failureKey)
	}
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
	prod.helperUseInventoryReady, tests.helperUseInventoryReady = true, true
	contexts = append([]netTypedContext(nil), contexts...)
	sort.Slice(contexts, func(i, j int) bool { return contexts[i].name < contexts[j].name })
	var findings []DetectedCapability
	var errors []string
	contextsComplete := !tests.helperTestSourceIncomplete && !prod.helperProductionSourceIncomplete
	if tests.helperTestSourceIncomplete {
		errors = append(errors, "internal test source inventory is incomplete; private helper precision is disabled")
	}
	if prod.helperProductionSourceIncomplete {
		errors = append(errors, "production source inventory is incomplete; private helper precision is disabled")
	}
	for _, context := range contexts {
		if context.name == "external-tests" || context.complete {
			continue
		}
		contextsComplete = false
		if context.name == "internal-tests" {
			errors = append(errors, "internal test type context is incomplete; private helper inventory cannot be proven complete")
		}
	}
	prod.helperUseInventoryComplete, tests.helperUseInventoryComplete = contextsComplete, contextsComplete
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
		sort.Strings(errors)
		return nil, errors
	}
	var inventory []helperUseInventoryRecord
	callerCount := 0
	callerInventoryExceeded := false
	productionOwnerInventoryRefused := false
	for _, context := range contexts {
		if context.name == "external-tests" {
			// A successfully type-checked external package can only bind its own
			// unexported declarations; spelling never links it to a prod object.
			continue
		}
		if !context.complete && context.name != "internal-tests" {
			continue
		}
		objects := make(map[*types.Func]struct {
			identity   helperDeclarationIdentity
			declObject *types.Func
		})
		for identity, declaration := range declarations {
			info := context.infos[identity.file]
			if info == nil {
				contextsComplete = false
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
		for _, name := range sortedFileKeys(context.files) {
			file := context.files[name]
			if len(objects) == 0 {
				break
			}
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
				callerCount++
				position := prod.fset.PositionFor(ident.Pos(), false)
				key := ownerSourceKey("production", context.name, resolved.identity.packagePath, name, position.Offset, fmt.Sprintf("%s:%d", resolved.identity.file, resolved.identity.offset))
				recordAdmitted := true
				if prod.helperOwnerLedger != nil && !prod.helperOwnerLedger.admit("inventory references", key, name, position.Offset) {
					recordAdmitted = false
					productionOwnerInventoryRefused = true
					if !callerInventoryExceeded {
						callerInventoryExceeded = true
					}
				}
				if prod.helperOwnerLedger != nil && !prod.helperOwnerLedger.admit("transfer work", key+"\x00inventory", name, position.Offset) {
					recordAdmitted = false
					productionOwnerInventoryRefused = true
					if !callerInventoryExceeded {
						callerInventoryExceeded = true
					}
				}
				if callerCount > maxHelperCallerUses && prod.helperOwnerLedger == nil && !callerInventoryExceeded {
					errors = append(errors, fmt.Sprintf("%s:%d: helper summary budget exceeded: caller inventory count %d exceeds %d", name, position.Line, maxHelperCallerUses+1, maxHelperCallerUses))
					callerInventoryExceeded = true
					contextsComplete = false
				}
				if callerCount <= maxHelperCallerUses && recordAdmitted {
					inventory = append(inventory, helperUseInventoryRecord{
						Context: context.name, Owner: context.owners[name], File: name,
						Offset: prod.fset.Position(ident.Pos()).Offset, Declaration: resolved.identity,
						DeclarationObject: resolved.declObject, UseObject: object, Use: ident, DirectCall: direct,
					})
				}
				if context.name == "internal-tests" && context.owners[name] == "tests" {
					line := tests.fset.Position(ident.Pos()).Line
					evidence := "production-private helper call from internal tests remains coarse"
					if !direct {
						evidence = "production-private helper function value from internal tests remains coarse"
					}
					findings = append(findings, DetectedCapability{File: name, Line: line, Capability: "net:*:*", Evidence: evidence, source: physicalSourcePosition(name, tests.fset, ident.Pos())})
				}
				return true
			})
		}
	}
	if callerInventoryExceeded {
		prod.helperUseInventoryComplete = false
		if !productionOwnerInventoryRefused {
			tests.helperUseInventoryComplete = false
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
	prod.helperUseInventoryComplete = contextsComplete && !callerInventoryExceeded
	tests.helperUseInventoryComplete = contextsComplete && (!callerInventoryExceeded || productionOwnerInventoryRefused)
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
	limits := helperAnalysisLimits{originStateEntries: maxHelperOriginStateEntries, resultOccurrences: maxHelperResultOccurrences}
	return buildHelperOriginFlowWithBudgets(scope, infos, newHelperScopeBudgets(limits), true)
}

func buildHelperOriginFlowWithBudgets(scope *sourceScope, infos map[string]*types.Info, budgets *helperScopeBudgets, reportBudgetErrors bool) *helperOriginFlow {
	if scope.helperOwnerLedger == nil {
		scope.helperOwnerLedger = newHelperOwnerLedger(scope.name, defaultHelperOwnerLimits())
	}
	// The public cross-view inventory is a producer only for private production
	// declarations. A tests scope still has to classify its own local helper
	// declarations after crossScopeHelperUses has marked intake as ready.
	inventoryPrecharged := scope.name == "production" && scope.helperUseInventoryReady && scope.helperUseInventoryComplete
	analysis := analyzeDirectHelperSummariesOwned(scope.name, scope.files, infos, scope.fset, scope.helperOwnerLedger, inventoryPrecharged, scope.helperCheckerContext)
	if budgets != nil {
		analysis.localLimits = budgets.limits
	}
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
		analysis:           analysis,
		files:              scope.files,
		infos:              infos,
		typedContexts:      helperTypedContextsByFile(scope, infos),
		sourceKeys:         helperPhysicalSourceKeys(scope),
		objects:            make(map[types.Object]helperTokenSet),
		unknownObjects:     make(map[types.Object]bool),
		unknownParameters:  make(map[*directHelperParameter]bool),
		supportedArgs:      make(map[*ast.CallExpr]map[int]bool),
		depths:             make(map[types.Object]map[acquisitionToken]int),
		resultSafe:         make(map[*ast.CallExpr]bool),
		callsiteByCall:     make(map[*ast.CallExpr]*directHelperCall),
		originsByUse:       make(map[helperSourceUse]handleOrigin),
		workFacts:          make(map[helperOriginSlotFact]bool),
		certifiedObjects:   make(map[types.Object]bool),
		precisionAllowed:   true,
		scopeBudgets:       budgets,
		reportBudgetErrors: reportBudgetErrors,
	}
	scratchRefused := false
	defer func() {
		if reportBudgetErrors && analysis.ownerLedger != nil {
			ownerFailures := analysis.ownerLedger.failures()
			if len(ownerFailures) != 0 {
				flow.precisionAllowed = false
				for _, failure := range ownerFailures {
					flow.errors = append(flow.errors, failure.Error())
				}
			}
		}
		if flow.budgetExceeded || scratchRefused {
			flow.precisionAllowed = false
		}
		if flow.budgetExceeded || !flow.precisionAllowed {
			clearHelperOriginPrecision(flow)
		}
	}()
	for _, callSite := range analysis.callSites {
		flow.callsiteByCall[callSite.call] = callSite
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
	if scope.name == "tests" && scope.helperTestSourceIncomplete {
		flow.precisionAllowed = false
		flow.errors = append(flow.errors, "test source inventory is incomplete; helper precision is disabled")
		return flow
	}
	if scope.name == "tests" && scope.helperUseInventoryReady && !scope.helperUseInventoryComplete {
		flow.precisionAllowed = false
		flow.errors = append(flow.errors, "test or production source inventory is incomplete; helper precision is disabled")
		return flow
	}
	if scope.name == "production" {
		if scope.helperProductionSourceIncomplete {
			flow.precisionAllowed = false
			flow.errors = append(flow.errors, "production source inventory is incomplete; helper precision is disabled")
			return flow
		}
		if scope.helperUseInventoryReady && !scope.helperUseInventoryComplete {
			flow.precisionAllowed = false
			flow.errors = append(flow.errors, "production helper-use inventory is incomplete; helper precision is disabled")
			return flow
		}
		for _, context := range scope.typedContexts {
			if context.name == "internal-tests" && !context.complete {
				flow.precisionAllowed = false
				flow.errors = append(flow.errors, "internal test helper-use context is incomplete; helper precision is disabled")
				return flow
			}
		}
	}
	if len(analysis.functions) == 0 || len(analysis.callSites) == 0 {
		return flow
	}
	if budgets != nil && (budgets.resultOccurrenceRefusal != "" || budgets.originStateRefusal != "") {
		scratchRefused = true
		flow.precisionAllowed = false
		return flow
	}
	occurrences := buildHelperObjectOccurrencesWithBudgets(scope, infos, analysis, budgets)
	flow.tokenCreations = occurrences.tokenCreations
	if occurrences.tokenCreationsExceeded {
		if analysis.ownerLedger != nil && analysis.ownerLedger.failure["transfer work"].Counter != "" {
			scratchRefused = true
			flow.precisionAllowed = false
			return flow
		}
		flow.transferWork = maxHelperTransferWork + 1
		flow.budgetExceeded = true
		flow.errors = append(flow.errors, fmt.Sprintf("%s:%d: helper summary budget exceeded: transfer work count %d exceeds %d", occurrences.tokenCreationFile, scope.fset.Position(occurrences.tokenCreationPos).Line, maxHelperTransferWork+1, maxHelperTransferWork))
		return flow
	}
	if occurrence := occurrences.resultOccurrenceError; occurrence != nil {
		scratchRefused = true
		flow.precisionAllowed = false
		if budgets != nil && budgets.resultOccurrenceRefusal == "" {
			budgets.resultOccurrenceRefusal = formatResultOccurrenceRefusal(scope, analysis, occurrence, budgets.resultOccurrenceAttempted, budgets.limits.resultOccurrences)
		}
		if reportBudgetErrors && budgets != nil {
			flow.errors = append(flow.errors, budgets.resultOccurrenceRefusal)
		}
	}
	for _, callSite := range analysis.callSites {
		if occurrences.resultOccurrenceError != nil {
			flow.resultSafe[callSite.call] = false
		} else {
			flow.resultSafe[callSite.call] = helperCallResultUseSafe(callSite, analysis, occurrences)
		}
	}
	// Start from exact recognized acquisitions and one-assignment local copies.
	assignments := make(map[types.Object][]helperExpressionSlot)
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
					source, supported := helperAssignmentSource(value.Rhs, index, info)
					if !supported {
						flow.unknownObjects[object] = true
					} else {
						assignments[object] = append(assignments[object], source)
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
					source, supported := helperAssignmentSource(value.Values, index, info)
					if !supported {
						flow.unknownObjects[object] = true
					} else {
						assignments[object] = append(assignments[object], source)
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
				for _, source := range expressions {
					file := filesByObject[object]
					tokens := flow.tokensForExprResult(source.expression, source.resultOrdinal, info, scope.name, file)
					if len(tokens) == 0 {
						valid = false
						break
					}
					for tokenValue := range tokens {
						candidate[tokenValue] = struct{}{}
					}
				}
				if valid && len(candidate) > 0 {
					if flow.mergeTokens(object, candidate) {
						changed = true
					}
					if flow.budgetExceeded {
						return
					}
				}
				if valid && len(candidate) > 0 {
					if call, ok := expressions[0].expression.(*ast.CallExpr); ok && flow.callsiteByCall[call] != nil && flow.resultSafe[call] {
						flow.certifiedObjects[object] = true
					}
					for tokenValue := range candidate {
						source := expressions[0]
						depth := flow.depthForExprResult(source.expression, source.resultOrdinal, info, tokenValue, scope.name, filesByObject[object])
						if flow.setForwardingDepth(object, tokenValue, depth) {
							changed = true
						}
					}
				}
			}
			for _, callSite := range analysis.callSites {
				if flow.budgetExceeded {
					return
				}
				for _, argumentOrdinal := range sortedArgumentOrdinals(callSite.argToParams) {
					parameterOrdinal := callSite.argToParams[argumentOrdinal]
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
					if flow.budgetExceeded {
						return
					}
					for tokenValue := range tokens {
						depth := flow.depthForExpr(callSite.call.Args[argumentOrdinal], info, tokenValue, scope.name, callSite.file) + 1
						if flow.setForwardingDepth(parameter.object, tokenValue, depth) {
							changed = true
						}
					}
				}
				if callSite.caller != nil {
					continue
				}
				if flow.propagateHelperReturns(callSite) {
					changed = true
				}
				if flow.budgetExceeded {
					return
				}
			}
			if !changed {
				break
			}
		}
	}
	transferKnownOrigins()
	if flow.budgetExceeded {
		return flow
	}
	// Any unrecognized actual makes the formal unknown for the whole scope,
	// even when another callsite supplies a known acquisition. Recompute from
	// the source acquisitions with those formals blocked so no transient token
	// can discharge a nested helper edge.
	for _, callSite := range analysis.callSites {
		for _, argumentOrdinal := range sortedArgumentOrdinals(callSite.argToParams) {
			parameterOrdinal := callSite.argToParams[argumentOrdinal]
			if argumentOrdinal >= len(callSite.call.Args) || parameterOrdinal >= len(callSite.callee.params) || callSite.callee.params[parameterOrdinal] == nil {
				continue
			}
			if len(flow.tokensForExpr(callSite.call.Args[argumentOrdinal], callSite.info, scope.name, callSite.file)) == 0 {
				flow.unknownParameters[callSite.callee.params[parameterOrdinal]] = true
			}
		}
	}
	for changed := true; changed; {
		changed = false
		for _, object := range assignmentObjects {
			if flow.unknownObjects[object] {
				continue
			}
			for _, source := range assignments[object] {
				if flow.expressionMayBeUnknownResult(source.expression, source.resultOrdinal, infosByObject[object], scope.name, filesByObject[object]) {
					flow.unknownObjects[object] = true
					changed = true
					break
				}
			}
		}
		for _, callSite := range analysis.callSites {
			for _, argumentOrdinal := range sortedArgumentOrdinals(callSite.argToParams) {
				parameterOrdinal := callSite.argToParams[argumentOrdinal]
				if argumentOrdinal >= len(callSite.call.Args) || parameterOrdinal >= len(callSite.callee.params) || callSite.callee.params[parameterOrdinal] == nil {
					continue
				}
				parameter := callSite.callee.params[parameterOrdinal]
				if !flow.unknownParameters[parameter] && flow.expressionMayBeUnknown(callSite.call.Args[argumentOrdinal], callSite.info, scope.name, callSite.file) {
					flow.unknownParameters[parameter] = true
					changed = true
				}
			}
		}
	}
	flow.objects = make(map[types.Object]helperTokenSet)
	flow.depths = make(map[types.Object]map[acquisitionToken]int)
	flow.certifiedObjects = make(map[types.Object]bool)
	transferKnownOrigins()
	if flow.budgetExceeded {
		return flow
	}
	for _, callSite := range analysis.callSites {
		for _, argumentOrdinal := range sortedArgumentOrdinals(callSite.argToParams) {
			parameterOrdinal := callSite.argToParams[argumentOrdinal]
			if argumentOrdinal >= len(callSite.call.Args) || parameterOrdinal >= len(callSite.callee.params) || callSite.callee.params[parameterOrdinal] == nil {
				continue
			}
			for tokenValue := range flow.tokensForExpr(callSite.call.Args[argumentOrdinal], callSite.info, scope.name, callSite.file) {
				flow.markHelperCallSupported(callSite, argumentOrdinal, tokenValue)
			}
		}
	}
	for _, function := range analysis.functions {
		for _, parameter := range function.params {
			if parameter != nil && parameter.safe && !flow.unknownParameters[parameter] && len(flow.objects[parameter.object]) != 0 {
				flow.certifiedObjects[parameter.object] = true
			}
		}
	}
	analysis.computeBudgets(flow)
	if len(analysis.budgetError) != 0 {
		flow.budgetExceeded = true
		for _, failure := range analysis.budgetError {
			flow.errors = append(flow.errors, fmt.Sprintf("%s:%d: helper summary budget exceeded: %s count %d exceeds %d", failure.File, failure.Offset, failure.Counter, failure.Count, failure.Limit))
		}
		return flow
	}
	if flow.budgetExceeded {
		if flow.budgetFailure != nil {
			failure := flow.budgetFailure
			flow.errors = append(flow.errors, fmt.Sprintf("%s:%d: helper summary budget exceeded: %s count %d exceeds %d", failure.File, failure.Offset, failure.Counter, failure.Count, failure.Limit))
		}
		return flow
	}
	baseWork := analysis.counts.Work
	factSet := make(map[helperOriginFact]struct{})
	if !flow.budgetExceeded {
		for _, callSite := range analysis.callSites {
			if !flow.resultSafe[callSite.call] || callSite.inClosure || callSite.effectBoundary || callSite.callee == nil || !callSite.callee.validUses {
				continue
			}
			for _, argumentOrdinal := range sortedArgumentOrdinals(callSite.argToParams) {
				parameterOrdinal := callSite.argToParams[argumentOrdinal]
				if argumentOrdinal >= len(callSite.call.Args) || parameterOrdinal >= len(callSite.callee.params) {
					continue
				}
				parameter := callSite.callee.params[parameterOrdinal]
				if parameter == nil || !parameter.safe || flow.unknownParameters[parameter] {
					continue
				}
				tokens := sortedAcquisitionTokens(flow.tokensForExpr(callSite.call.Args[argumentOrdinal], callSite.info, scope.name, callSite.file))
				for _, origin := range tokens {
					if origin.scope != scope.name {
						continue
					}
					for _, use := range parameter.uses {
						resultOrdinal := -1
						for _, returned := range callSite.callee.returns {
							if returned.parameterOrdinal == parameterOrdinal && returned.use == use {
								resultOrdinal = returned.resultOrdinal
								break
							}
						}
						fact := helperOriginFact{Token: origin, Function: callSite.callee.key, ParameterOrdinal: parameterOrdinal, ResultOrdinal: resultOrdinal, Use: use}
						if _, exists := factSet[fact]; exists {
							continue
						}
						if analysis.ownerLedger != nil {
							useKey := ownerSourceKey(analysis.ownerLedger.owner, "token-use", fact.Function.packagePath, fact.Use.file, fact.Use.offset, fmt.Sprintf("token=%s:%s:%d:%s:%s:%s:%d;function=%s:%d;parameter=%d", fact.Token.scope, fact.Token.file, fact.Token.offset, fact.Token.kind, fact.Token.action, fact.Token.target, fact.Token.resultOrdinal, fact.Function.file, fact.Function.offset, fact.ParameterOrdinal))
							if !analysis.ownerLedger.admit("transfer work", useKey, fact.Use.file, fact.Use.offset) {
								flow.budgetExceeded = true
								break
							}
						} else if baseWork+len(factSet)+1 > maxHelperTransferWork {
							flow.transferWork = maxHelperTransferWork + 1
							flow.budgetExceeded = true
							flow.budgetFailure = &helperSummaryBudgetFailure{Counter: "transfer work", Scope: scope.name, File: callSite.file, Offset: callSite.offset, Count: maxHelperTransferWork + 1, Limit: maxHelperTransferWork}
							break
						}
						factSet[fact] = struct{}{}
					}
					if flow.budgetExceeded {
						break
					}
				}
				if flow.budgetExceeded {
					break
				}
			}
			if flow.budgetExceeded {
				break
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
	if !flow.budgetExceeded && flow.precisionAllowed {
		flow.buildReceiverOrigins(scope)
	}
	if flow.budgetExceeded {
		flow.facts = nil
		flow.originsByUse = make(map[helperSourceUse]handleOrigin)
		flow.supportedArgs = make(map[*ast.CallExpr]map[int]bool)
		if flow.budgetFailure != nil {
			failure := flow.budgetFailure
			flow.errors = append(flow.errors, fmt.Sprintf("%s:%d: helper summary budget exceeded: %s count %d exceeds %d", failure.File, failure.Offset, failure.Counter, failure.Count, failure.Limit))
		}
	} else {
		analysis.computeBudgets(flow)
		for _, failure := range analysis.budgetError {
			flow.errors = append(flow.errors, fmt.Sprintf("%s:%d: helper summary budget exceeded: %s count %d exceeds %d", failure.File, failure.Offset, failure.Counter, failure.Count, failure.Limit))
			flow.budgetExceeded = true
		}
	}
	return flow
}

// clearHelperOriginPrecision removes unpublished A1 proof state after any
// refusal. Baseline coarse findings and nonpassing refusal diagnostics remain.
func clearHelperOriginPrecision(flow *helperOriginFlow) {
	flow.supportedArgs = make(map[*ast.CallExpr]map[int]bool)
	flow.facts = nil
	flow.originsByUse = make(map[helperSourceUse]handleOrigin)
	flow.resultSafe = make(map[*ast.CallExpr]bool)
	flow.objects = make(map[types.Object]helperTokenSet)
	flow.unknownObjects = make(map[types.Object]bool)
	flow.unknownParameters = make(map[*directHelperParameter]bool)
	flow.depths = make(map[types.Object]map[acquisitionToken]int)
	flow.certifiedObjects = make(map[types.Object]bool)
	flow.workFacts = make(map[helperOriginSlotFact]bool)
	flow.callsiteByCall = make(map[*ast.CallExpr]*directHelperCall)
}

func sortedFileKeys(files map[string]*ast.File) []string {
	keys := make([]string, 0, len(files))
	for key := range files {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	return keys
}

func helperCallArgumentMap(call *ast.CallExpr, info *types.Info, function *directHelperFunction) (map[int]int, bool) {
	if call == nil || info == nil || function == nil || function.object == nil || call.Ellipsis.IsValid() {
		return nil, false
	}
	signature, ok := function.object.Type().(*types.Signature)
	if !ok || signature.Variadic() || len(call.Args) != signature.Params().Len() {
		return nil, false
	}
	if len(call.Args) == 1 {
		if _, tuple := info.TypeOf(call.Args[0]).(*types.Tuple); tuple {
			// Multi-result argument expansion needs slot-aware proof edges. Until
			// those are represented, preserve the source call as coarse.
			return nil, false
		}
	}
	bindings := make(map[int]int)
	for ordinal, argument := range call.Args {
		argumentType := info.TypeOf(argument)
		parameterType := signature.Params().At(ordinal).Type()
		if argumentType == nil || !types.AssignableTo(argumentType, parameterType) {
			return nil, false
		}
		if ordinal < len(function.params) && function.params[ordinal] != nil {
			bindings[ordinal] = ordinal
		}
	}
	return bindings, true
}

func sortedArgumentOrdinals(arguments map[int]int) []int {
	ordinals := make([]int, 0, len(arguments))
	for ordinal := range arguments {
		ordinals = append(ordinals, ordinal)
	}
	sort.Ints(ordinals)
	return ordinals
}

func (flow *helperOriginFlow) tokensForExpr(expression ast.Expr, info *types.Info, scope, file string) helperTokenSet {
	return flow.tokensForExprResult(expression, -1, info, scope, file)
}

func (flow *helperOriginFlow) tokensForExprResult(expression ast.Expr, resultOrdinal int, info *types.Info, scope, file string) helperTokenSet {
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
		if resultOrdinal >= 0 && tokenValue.resultOrdinal != resultOrdinal {
			return nil
		}
		return helperTokenSet{tokenValue: {}}
	}
	calleeIdent, ok := call.Fun.(*ast.Ident)
	if !ok || hasGenericInstance(info, calleeIdent) {
		return nil
	}
	calleeObject, _ := info.Uses[calleeIdent].(*types.Func)
	callee := flow.analysis.byObject[calleeObject]
	callSite := flow.callsiteByCall[call]
	if callee == nil || !callee.validUses || callSite == nil || callSite.inClosure || callSite.effectBoundary || !flow.resultSafe[call] {
		return nil
	}
	if resultOrdinal < 0 {
		resultOrdinal = singleHandleResultOrdinal(callee.object)
	}
	if resultOrdinal < 0 {
		return nil
	}
	return flow.tokensForHelperResult(call, info, scope, file, resultOrdinal, callee, callSite)
}

func (flow *helperOriginFlow) expressionMayBeUnknown(expression ast.Expr, info *types.Info, scope, file string) bool {
	return flow.expressionMayBeUnknownResult(expression, -1, info, scope, file)
}

func (flow *helperOriginFlow) expressionMayBeUnknownResult(expression ast.Expr, resultOrdinal int, info *types.Info, scope, file string) bool {
	if expression == nil || info == nil {
		return true
	}
	for {
		paren, ok := expression.(*ast.ParenExpr)
		if !ok {
			break
		}
		expression = paren.X
	}
	call, isCall := expression.(*ast.CallExpr)
	if isCall {
		if tokenValue, acquisition := acquisitionTokenForCall(scope, file, call, info, flow.analysis.fset); acquisition {
			return resultOrdinal >= 0 && tokenValue.resultOrdinal != resultOrdinal
		}
	}
	if ident, ok := expression.(*ast.Ident); ok {
		object := info.Uses[ident]
		if object == nil {
			object = info.Defs[ident]
		}
		return flow.objectMayBeUnknown(object)
	}
	if isCall {
		if calleeIdent, ok := call.Fun.(*ast.Ident); ok && !hasGenericInstance(info, calleeIdent) {
			calleeObject, _ := info.Uses[calleeIdent].(*types.Func)
			if callee := flow.analysis.byObject[calleeObject]; callee != nil {
				callSite := flow.callsiteByCall[call]
				if callSite == nil || callSite.inClosure || callSite.effectBoundary || !flow.resultSafe[call] || !callee.validUses {
					return true
				}
				if resultOrdinal < 0 {
					resultOrdinal = singleHandleResultOrdinal(callee.object)
				}
				found := false
				for _, returned := range callee.returns {
					if returned.resultOrdinal != resultOrdinal || returned.parameterOrdinal >= len(call.Args) || returned.parameterOrdinal >= len(callee.params) {
						continue
					}
					parameter := callee.params[returned.parameterOrdinal]
					if parameter == nil {
						return true
					}
					found = true
					if flow.unknownParameters[parameter] || flow.expressionMayBeUnknownResult(call.Args[returned.parameterOrdinal], -1, info, scope, file) {
						return true
					}
				}
				if !found {
					return true
				}
			}
		}
		return len(flow.tokensForExprResult(call, resultOrdinal, info, scope, file)) == 0
	}
	return true
}

func (flow *helperOriginFlow) objectMayBeUnknown(object types.Object) bool {
	return object == nil || flow.objectIsUnknown(object) || len(flow.objects[object]) == 0
}

func (flow *helperOriginFlow) tokensForHelperResult(call *ast.CallExpr, info *types.Info, scope, file string, resultOrdinal int, callee *directHelperFunction, callSite *directHelperCall) helperTokenSet {
	result := helperTokenSet{}
	foundAlternative := false
	for _, returned := range callee.returns {
		if returned.resultOrdinal != resultOrdinal || returned.parameterOrdinal >= len(call.Args) {
			continue
		}
		parameter := callee.params[returned.parameterOrdinal]
		if parameter == nil || !parameter.safe || flow.unknownParameters[parameter] {
			return nil
		}
		actual := flow.tokensForExpr(call.Args[returned.parameterOrdinal], info, scope, file)
		if len(actual) == 0 {
			return nil
		}
		foundAlternative = true
		for tokenValue := range actual {
			result[tokenValue] = struct{}{}
		}
	}
	if !foundAlternative {
		return nil
	}
	return result
}

func (flow *helperOriginFlow) depthForExpr(expression ast.Expr, info *types.Info, tokenValue acquisitionToken, scope, file string) int {
	return flow.depthForExprResult(expression, -1, info, tokenValue, scope, file)
}

func (flow *helperOriginFlow) depthForExprResult(expression ast.Expr, resultOrdinal int, info *types.Info, tokenValue acquisitionToken, scope, file string) int {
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
	if resultOrdinal < 0 {
		resultOrdinal = singleHandleResultOrdinal(callee.object)
	}
	if resultOrdinal < 0 {
		return 0
	}
	depth := 0
	for _, returned := range callee.returns {
		if returned.resultOrdinal != resultOrdinal {
			continue
		}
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
	op, known := classifyNetCall(function, receiver, call, info, nil, originUnknown, fset.Position(call.Pos()).Line)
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
	orderedTokens := sortedAcquisitionTokens(incoming)
	stateCount := len(flow.workFacts)
	var newTokens []acquisitionToken
	for _, tokenValue := range orderedTokens {
		fact := helperOriginSlotFact{Object: object, Token: tokenValue}
		if _, exists := flow.workFacts[fact]; exists {
			continue
		}
		newTokens = append(newTokens, tokenValue)
	}
	if len(newTokens) == 0 {
		return mergeHelperTokens(flow.objects, object, incoming)
	}
	if flow.scopeBudgets != nil {
		if !flow.scopeBudgets.admitOriginStateBatch(len(newTokens)) {
			if flow.scopeBudgets.originStateRefusal != "" {
				flow.originStateRefused = true
				flow.budgetExceeded = true
				flow.precisionAllowed = false
				return false
			}
			remaining := flow.scopeBudgets.limits.originStateEntries - flow.scopeBudgets.originStateCount
			if remaining < 0 || remaining >= len(newTokens) {
				flow.budgetExceeded = true
				flow.precisionAllowed = false
				return false
			}
			flow.refuseOriginState(object, newTokens[remaining], flow.scopeBudgets.originStateAttempted)
			return false
		}
	} else if stateCount+len(newTokens) > maxHelperOriginStateEntries {
		remaining := maxHelperOriginStateEntries - stateCount
		if remaining < 0 || remaining >= len(newTokens) {
			flow.budgetExceeded = true
			flow.precisionAllowed = false
			return false
		}
		flow.refuseOriginState(object, newTokens[remaining], maxHelperOriginStateEntries+1)
		return false
	}
	for _, tokenValue := range newTokens {
		flow.workFacts[helperOriginSlotFact{Object: object, Token: tokenValue}] = true
	}
	return mergeHelperTokens(flow.objects, object, incoming)
}

func (flow *helperOriginFlow) refuseOriginState(object types.Object, tokenValue acquisitionToken, attempted int) {
	if flow.originStateRefused {
		flow.budgetExceeded = true
		return
	}
	flow.originStateRefused = true
	flow.budgetExceeded = true
	flow.precisionAllowed = false
	position := token.Position{}
	fileKey := ""
	if flow.analysis != nil && flow.analysis.fset != nil && object != nil {
		position = flow.analysis.fset.PositionFor(object.Pos(), false)
		fileKey = flow.sourceKeys[flow.analysis.fset.File(object.Pos())]
	}
	file := cleanOwnerPath(fileKey)
	if file == "" || file == "." {
		file = cleanOwnerPath(tokenValue.file)
	}
	packagePath := ""
	if object != nil && object.Pkg() != nil {
		packagePath = object.Pkg().Path()
	}
	context := flow.typedContexts[file]
	if context == "" {
		context = "single-context"
	}
	objectName := "<unknown>"
	objectKind, objectOrdinal := "local", -1
	if object != nil {
		objectName = object.Name()
		objectKind, objectOrdinal = helperOriginSlotRole(object, flow.analysis)
	}
	limit := maxHelperOriginStateEntries
	if flow.scopeBudgets != nil {
		limit = flow.scopeBudgets.limits.originStateEntries
	}
	message := fmt.Sprintf("origin-state storage count %d exceeds %d scope=%s context=%s slot={package=%s file=%s offset=%d kind=%s ordinal=%d name=%s} token={scope=%s file=%s offset=%d kind=%s action=%s target=%s result=%d}", attempted, limit, flow.analysis.scope, context, packagePath, file, position.Offset, objectKind, objectOrdinal, objectName, tokenValue.scope, tokenValue.file, tokenValue.offset, tokenValue.kind, tokenValue.action, tokenValue.target, tokenValue.resultOrdinal)
	if flow.scopeBudgets != nil && flow.scopeBudgets.originStateRefusal == "" {
		flow.scopeBudgets.originStateRefusal = message
	}
	if flow.reportBudgetErrors || flow.scopeBudgets == nil {
		flow.errors = append(flow.errors, message)
	}
	flow.facts = nil
	flow.originsByUse = make(map[helperSourceUse]handleOrigin)
	flow.supportedArgs = make(map[*ast.CallExpr]map[int]bool)
	flow.resultSafe = make(map[*ast.CallExpr]bool)
	flow.objects = make(map[types.Object]helperTokenSet)
	flow.depths = make(map[types.Object]map[acquisitionToken]int)
	flow.certifiedObjects = make(map[types.Object]bool)
}

func helperOriginSlotRole(object types.Object, analysis *directHelperAnalysis) (string, int) {
	if object == nil || analysis == nil {
		return "local", -1
	}
	for _, function := range analysis.functions {
		for _, parameter := range function.params {
			if parameter != nil && parameter.object == object {
				return "parameter", parameter.ordinal
			}
		}
		if function.decl == nil || function.decl.Type == nil || function.decl.Type.Results == nil {
			continue
		}
		ordinal := 0
		for _, field := range function.decl.Type.Results.List {
			if field.Type == nil {
				continue
			}
			for _, ident := range field.Names {
				if function.info.Defs[ident] == object {
					return "result", ordinal
				}
				ordinal++
			}
			if len(field.Names) == 0 {
				ordinal++
			}
		}
	}
	return "local", -1
}

func helperTypedContextsByFile(scope *sourceScope, infos map[string]*types.Info) map[string]string {
	contexts := make(map[string]string)
	if scope == nil || len(scope.typedContexts) == 0 {
		return contexts
	}
	for _, file := range sortedFileKeysFromInfos(infos) {
		for _, context := range scope.typedContexts {
			if context.infos[file] == infos[file] && context.files[file] == scope.files[file] {
				contexts[cleanOwnerPath(file)] = context.name
				break
			}
		}
	}
	return contexts
}

func helperPhysicalSourceKeys(scope *sourceScope) map[*token.File]string {
	keys := make(map[*token.File]string)
	if scope == nil || scope.fset == nil {
		return keys
	}
	for _, name := range sortedFileKeys(scope.files) {
		file := scope.files[name]
		if file == nil {
			continue
		}
		if physical := scope.fset.File(file.Pos()); physical != nil {
			keys[physical] = name
		}
	}
	return keys
}

func sortedFileKeysFromInfos(infos map[string]*types.Info) []string {
	keys := make([]string, 0, len(infos))
	for file := range infos {
		keys = append(keys, file)
	}
	sort.Strings(keys)
	return keys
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

func buildHelperObjectOccurrences(scope *sourceScope, infos map[string]*types.Info, analysis *directHelperAnalysis) *helperObjectOccurrences {
	limits := helperAnalysisLimits{originStateEntries: maxHelperOriginStateEntries, resultOccurrences: maxHelperResultOccurrences}
	return buildHelperObjectOccurrencesWithBudgets(scope, infos, analysis, newHelperScopeBudgets(limits))
}

func buildHelperObjectOccurrencesWithBudgets(scope *sourceScope, infos map[string]*types.Info, analysis *directHelperAnalysis, budgets *helperScopeBudgets) *helperObjectOccurrences {
	index := &helperObjectOccurrences{reads: make(map[types.Object][]helperObjectOccurrence), writes: make(map[types.Object]int)}
	resultTargets := helperResultTargetObjects(analysis)
	contextByFile := helperTypedContextsByFile(scope, infos)
	physicalKeys := helperPhysicalSourceKeys(scope)
	files := sortedFileKeys(scope.files)
	sort.Slice(files, func(i, j int) bool {
		left := cleanOwnerPath(files[i])
		right := cleanOwnerPath(files[j])
		return left < right
	})
	admit := func(object types.Object, ident *ast.Ident, info *types.Info, fileName, role string) bool {
		physical := scope.fset.File(ident.Pos())
		owner := physicalKeys[physical]
		if owner == "" {
			owner = fileName
		}
		contextName := contextByFile[cleanOwnerPath(fileName)]
		if contextName == "" {
			contextName = "single-context"
		}
		occurrence := helperObjectOccurrence{file: cleanOwnerPath(owner), context: contextName, role: role, ident: ident, info: info}
		if budgets != nil {
			if !budgets.admitResultOccurrence() {
				index.resultOccurrenceError = &occurrence
				return false
			}
		} else if index.count >= maxHelperResultOccurrences {
			index.resultOccurrenceError = &occurrence
			return false
		}
		index.count++
		if role == "read" {
			index.reads[object] = append(index.reads[object], occurrence)
		} else {
			index.writes[object]++
		}
		return true
	}
	for _, fileName := range files {
		if index.tokenCreationsExceeded || index.resultOccurrenceError != nil {
			break
		}
		file, info := scope.files[fileName], infos[fileName]
		if file == nil || info == nil || isGeneratedCapabilityFile(fileName) {
			continue
		}
		ast.Inspect(file, func(node ast.Node) bool {
			if index.tokenCreationsExceeded || index.resultOccurrenceError != nil {
				return false
			}
			if call, ok := node.(*ast.CallExpr); ok {
				if tokenValue, acquisition := acquisitionTokenForCall(scope.name, fileName, call, info, scope.fset); acquisition {
					if analysis.ownerLedger != nil {
						position := scope.fset.PositionFor(call.Pos(), false)
						tokenKey := ownerSourceKey(analysis.ownerLedger.owner, scope.name, "", tokenValue.file, tokenValue.offset, fmt.Sprintf("%s:%s:%s:%d", tokenValue.kind, tokenValue.action, tokenValue.target, tokenValue.resultOrdinal))
						if !analysis.ownerLedger.admit("transfer work", tokenKey+"\x00acquisition", fileName, position.Offset) {
							index.tokenCreationsExceeded = true
							index.tokenCreationFile = fileName
							index.tokenCreationPos = call.Pos()
							return false
						}
					}
					index.tokenCreations++
					if index.tokenCreations > maxHelperTransferWork {
						index.tokenCreationsExceeded = true
						index.tokenCreationFile = fileName
						index.tokenCreationPos = call.Pos()
						return false
					}
				}
			}
			switch value := node.(type) {
			case *ast.AssignStmt:
				for _, lhs := range value.Lhs {
					if ident, ok := unparenthesizedIdent(lhs); ok {
						if object := helperObjectAt(info, ident); object != nil && resultTargets[object] {
							if !admit(object, ident, info, fileName, "write") {
								return false
							}
						}
					}
				}
			case *ast.ValueSpec:
				for _, ident := range value.Names {
					if object := helperObjectAt(info, ident); object != nil && resultTargets[object] {
						if !admit(object, ident, info, fileName, "write") {
							return false
						}
					}
				}
			case *ast.IncDecStmt:
				if ident, ok := unparenthesizedIdent(value.X); ok {
					if object := helperObjectAt(info, ident); object != nil && resultTargets[object] {
						if !admit(object, ident, info, fileName, "write") {
							return false
						}
					}
				}
			}
			if ident, ok := node.(*ast.Ident); ok {
				if object := info.Uses[ident]; object != nil && resultTargets[object] {
					if !admit(object, ident, info, fileName, "read") {
						return false
					}
				}
			}
			return true
		})
	}
	return index
}

func formatResultOccurrenceRefusal(scope *sourceScope, analysis *directHelperAnalysis, occurrence *helperObjectOccurrence, attempted, limit int) string {
	if scope == nil || scope.fset == nil || occurrence == nil || occurrence.ident == nil {
		return fmt.Sprintf("result-occurrence index storage count %d exceeds %d scope=unknown", attempted, limit)
	}
	position := scope.fset.PositionFor(occurrence.ident.Pos(), false)
	packagePath, objectFile, objectOffset, objectKind, ordinal, objectName := "", "", 0, "local", -1, "<unknown>"
	physicalKeys := helperPhysicalSourceKeys(scope)
	if occurrence.info != nil {
		object := occurrence.info.Uses[occurrence.ident]
		if object == nil {
			object = occurrence.info.Defs[occurrence.ident]
		}
		if object != nil {
			objectName = object.Name()
			if object.Pkg() != nil {
				packagePath = object.Pkg().Path()
			}
			declaration := scope.fset.PositionFor(object.Pos(), false)
			objectOffset = declaration.Offset
			if objectFileRef := scope.fset.File(object.Pos()); objectFileRef != nil {
				objectFile = physicalKeys[objectFileRef]
			}
			objectKind, ordinal = helperOriginSlotRole(object, analysis)
		}
	}
	if objectFile == "" {
		objectFile = occurrence.file
	}
	return fmt.Sprintf("%s:%d: result-occurrence index storage count %d exceeds %d scope=%s context=%s occurrence={file=%s offset=%d object={package=%s file=%s offset=%d kind=%s ordinal=%d name=%s} role=%s}", occurrence.file, position.Line, attempted, limit, scope.name, occurrence.context, occurrence.file, position.Offset, packagePath, objectFile, objectOffset, objectKind, ordinal, objectName, occurrence.role)
}

func helperResultTargetObjects(analysis *directHelperAnalysis) map[types.Object]bool {
	targets := make(map[types.Object]bool)
	if analysis == nil {
		return targets
	}
	for _, callSite := range analysis.callSites {
		if callSite == nil || callSite.callee == nil || callSite.call == nil || callSite.info == nil {
			continue
		}
		signature, _ := callSite.callee.object.Type().(*types.Signature)
		if signature == nil {
			continue
		}
		var expressions []ast.Expr
		switch parent := analysis.parents[callSite.file][callSite.call].(type) {
		case *ast.AssignStmt:
			if len(parent.Rhs) == 1 && parent.Rhs[0] == callSite.call {
				expressions = parent.Lhs
			}
		case *ast.ValueSpec:
			if len(parent.Values) == 1 && parent.Values[0] == callSite.call {
				for _, name := range parent.Names {
					expressions = append(expressions, name)
				}
			}
		}
		for ordinal := 0; ordinal < signature.Results().Len() && ordinal < len(expressions); ordinal++ {
			if !isNetHandleType(signature.Results().At(ordinal).Type()) {
				continue
			}
			ident, ok := unparenthesizedIdent(expressions[ordinal])
			if !ok || ident.Name == "_" {
				continue
			}
			object := callSite.info.Defs[ident]
			if object == nil {
				object = callSite.info.Uses[ident]
			}
			if object != nil && isNetHandleType(object.Type()) {
				targets[object] = true
			}
		}
	}
	return targets
}

func helperCallResultUseSafe(callSite *directHelperCall, analysis *directHelperAnalysis, occurrences *helperObjectOccurrences) bool {
	if callSite == nil || callSite.callee == nil || callSite.call == nil || callSite.inClosure || callSite.effectBoundary || !callSite.callee.validUses {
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
		if object == nil || !isNetHandleType(object.Type()) || object.Pkg() != nil && object.Parent() == object.Pkg().Scope() {
			return false
		}
		if occurrences == nil || occurrences.writes[object] != 1 || len(occurrences.reads[object]) == 0 {
			return false
		}
		for _, occurrence := range occurrences.reads[object] {
			parentsForFile := analysis.parents[occurrence.file]
			if helperUseInsideDeferredOrClosure(occurrence.ident, parentsForFile) {
				return false
			}
			parent := parentsForFile[occurrence.ident]
			switch value := parent.(type) {
			case *ast.SelectorExpr:
				call, ok := parentsForFile[value].(*ast.CallExpr)
				if !ok || call.Fun != value || !knownNetHandleMethod(value.Sel.Name) {
					return false
				}
			case *ast.CallExpr:
				if helperCallArgument(value, occurrence.ident) < 0 {
					return false
				}
				calleeIdent, ok := value.Fun.(*ast.Ident)
				if !ok {
					return false
				}
				calleeObject, _ := occurrence.info.Uses[calleeIdent].(*types.Func)
				callee := analysis.byObject[calleeObject]
				arg := helperCallArgument(value, occurrence.ident)
				if callee == nil || arg < 0 || arg >= len(callee.params) || callee.params[arg] == nil || !callee.params[arg].safe {
					return false
				}
			default:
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
	for resultOrdinal := 0; resultOrdinal < len(lhs); resultOrdinal++ {
		if resultOrdinal >= callSite.callee.object.Type().(*types.Signature).Results().Len() || !isNetHandleType(callSite.callee.object.Type().(*types.Signature).Results().At(resultOrdinal).Type()) {
			continue
		}
		tokens := flow.tokensForHelperResult(callSite.call, callSite.info, flow.analysis.scope, callSite.file, resultOrdinal, callSite.callee, callSite)
		if len(tokens) == 0 {
			continue
		}
		target, ok := unparenthesizedIdent(lhs[resultOrdinal])
		if !ok {
			continue
		}
		object := helperObjectAt(callSite.info, target)
		if object == nil || !isNetHandleType(object.Type()) || flow.unknownObjects[object] {
			continue
		}
		if flow.mergeTokens(object, tokens) {
			changed = true
		}
		if flow.budgetExceeded {
			return changed
		}
		flow.certifiedObjects[object] = true
		for tokenValue := range tokens {
			depth := 0
			for _, returned := range callSite.callee.returns {
				if returned.resultOrdinal != resultOrdinal || returned.parameterOrdinal >= len(callSite.call.Args) {
					continue
				}
				candidate := flow.depthForExpr(callSite.call.Args[returned.parameterOrdinal], callSite.info, tokenValue, flow.analysis.scope, callSite.file) + 2
				if candidate > depth {
					depth = candidate
				}
			}
			if flow.setForwardingDepth(object, tokenValue, depth) {
				changed = true
			}
		}
	}
	return changed
}

func (flow *helperOriginFlow) setForwardingDepth(object types.Object, tokenValue acquisitionToken, depth int) bool {
	if flow.depths[object] == nil {
		flow.depths[object] = make(map[acquisitionToken]int)
	}
	if depth > flow.depths[object][tokenValue] {
		flow.depths[object][tokenValue] = depth
		return true
	}
	return false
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

func (flow *helperOriginFlow) buildReceiverOrigins(scope *sourceScope) {
	for _, fileName := range sortedFileKeys(flow.files) {
		file, info := flow.files[fileName], flow.infos[fileName]
		if file == nil || info == nil || isGeneratedCapabilityFile(fileName) {
			continue
		}
		parents := flow.analysis.parents[fileName]
		ast.Inspect(file, func(node ast.Node) bool {
			ident, ok := node.(*ast.Ident)
			if !ok {
				return true
			}
			selector, ok := parents[ident].(*ast.SelectorExpr)
			if !ok || selector.X != ident || !knownNetHandleMethod(selector.Sel.Name) {
				return true
			}
			call, ok := parents[selector].(*ast.CallExpr)
			if !ok || call.Fun != selector || info.Selections[selector] == nil {
				return true
			}
			object := info.Uses[ident]
			if object == nil {
				object = info.Defs[ident]
			}
			if object == nil || flow.objectIsUnknown(object) || !flow.certifiedObjects[object] {
				return true
			}
			origin, known := originForTokenSet(flow.objects[object], false)
			if known {
				position := scope.fset.Position(ident.Pos())
				flow.originsByUse[helperSourceUse{file: fileName, offset: position.Offset}] = origin
			}
			return true
		})
	}
}

func (flow *helperOriginFlow) originForReceiver(file string, expression ast.Expr, fset *token.FileSet) handleOrigin {
	ident, ok := expression.(*ast.Ident)
	if !ok || fset == nil {
		return originUnknown
	}
	position := fset.Position(ident.Pos())
	return flow.originsByUse[helperSourceUse{file: file, offset: position.Offset}]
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
