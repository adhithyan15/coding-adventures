package npm

// What the pack reads of a compiler configuration, and which options it takes.
//
// The options are a list of what is allowed, not of what is forbidden: an
// option that is not here is refused, so that noCheck, allowJs, paths,
// baseUrl, rootDirs, typeRoots, outFile and whatever comes next cannot weaken
// the type check or move where an import leads.

import (
	"errors"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// plainOptions change what is emitted or which types are known.
var plainOptions = []string{"target", "module", "moduleResolution", "lib", "types", "outDir", "rootDir",
	"declaration", "declarationMap", "sourceMap", "removeComments", "noEmitOnError", "esModuleInterop",
	"allowSyntheticDefaultImports", "isolatedModules", "verbatimModuleSyntax", "resolveJsonModule",
	"forceConsistentCasingInFileNames", "skipLibCheck"}

// strictOptions make the check stricter when true, so only true is taken.
var strictOptions = []string{"strict", "noImplicitAny", "noImplicitThis", "strictNullChecks",
	"strictFunctionTypes", "strictBindCallApply", "strictPropertyInitialization", "alwaysStrict",
	"useUnknownInCatchVariables", "noUncheckedIndexedAccess", "exactOptionalPropertyTypes", "noImplicitReturns",
	"noImplicitOverride", "noUnusedLocals", "noUnusedParameters", "noFallthroughCasesInSwitch"}

var configKeys = []string{"$schema", "extends", "files", "include", "exclude", "references", "compilerOptions"}

// compilerConfig is the part of a compiler configuration the pack uses.
type compilerConfig struct {
	Files           []string
	Extends         string
	Patterns        bool // it has a non-empty include, exclude or references
	Strict          bool // it says "strict": true
	OutDir, RootDir string
	SourceMap       *bool // nil when this configuration does not say
}

func parseConfig(read kp.Reader, name string) (compilerConfig, error) {
	var c compilerConfig
	data, err := read.ReadFile(name)
	if err != nil {
		return c, err
	}
	if err := sourceText(name, data); err != nil {
		return c, err
	}
	o, err := readObject(read, name)
	if err != nil {
		return c, err
	}
	bad := func(err error) (compilerConfig, error) { return c, mismatch(name + ": " + err.Error()) }
	if err := onlyKeys(o, configKeys...); err != nil {
		return bad(err)
	}
	if c.Files, err = stringList(o, "files"); err != nil {
		return bad(err)
	}
	for _, key := range []string{"include", "exclude", "references"} {
		if v, present := o[key]; present {
			list, ok := v.([]any)
			if !ok {
				return bad(errors.New(key + " is not a list"))
			}
			c.Patterns = c.Patterns || len(list) > 0
		}
	}
	if v, present := o["extends"]; present {
		s, ok := v.(string)
		if !ok || s == "" {
			return bad(errors.New("extends is one path"))
		}
		c.Extends = s
	}
	v, present := o["compilerOptions"]
	if !present {
		return c, nil
	}
	options, ok := v.(object)
	if !ok {
		return bad(errors.New("compilerOptions is not an object"))
	}
	if err := onlyKeys(options, append(append([]string(nil), plainOptions...), strictOptions...)...); err != nil {
		return bad(err)
	}
	for _, key := range strictOptions {
		if v, present := options[key]; present && v != true {
			return bad(errors.New(key + " may only be true"))
		}
	}
	c.Strict = options["strict"] == true
	if v, present := options["sourceMap"]; present {
		b, ok := v.(bool)
		if !ok {
			return bad(errors.New("sourceMap is true or false"))
		}
		c.SourceMap = &b
	}
	for key, into := range map[string]*string{"outDir": &c.OutDir, "rootDir": &c.RootDir} {
		if v, present := options[key]; present {
			s, ok := v.(string)
			if !ok {
				return bad(errors.New(key + " is not a path"))
			}
			*into = s
		}
	}
	return c, nil
}
