package nativecapture

import (
	"strconv"
	"unicode/utf8"
)

// jsonBytes is a counting pass or a pre-sized emitting pass. In counting mode
// it retains no representation at all. Every addition subtracts from a small
// admitted limit first, so integer overflow cannot turn refusal into success.
// No encoding/json buffer or reflection-based future struct projection exists.
type jsonBytes struct {
	data        []byte
	size, limit int
	emit        bool
	err         error
}

func (w *jsonBytes) raw(s string) {
	if w.err != nil {
		return
	}
	if len(s) > w.limit-w.size {
		w.err = reject("encoding", "byte_limit")
		return
	}
	w.size += len(s)
	if w.emit {
		w.data = append(w.data, s...)
	}
}
func (w *jsonBytes) text(s string) {
	w.raw(`"`)
	for i := 0; i < len(s) && w.err == nil; {
		r, n := utf8.DecodeRuneInString(s[i:])
		if r == utf8.RuneError && n == 1 {
			w.err = reject("encoding", "utf8")
			return
		}
		switch r {
		case '"':
			w.raw(`\"`)
		case '\\':
			w.raw(`\\`)
		case '\b':
			w.raw(`\b`)
		case '\f':
			w.raw(`\f`)
		case '\n':
			w.raw(`\n`)
		case '\r':
			w.raw(`\r`)
		case '\t':
			w.raw(`\t`)
		case '\u2028':
			w.raw(`\u2028`)
		case '\u2029':
			w.raw(`\u2029`)
		default:
			if r < 32 {
				const digits = "0123456789abcdef"
				w.raw(`\u00`)
				w.raw(digits[int(r)>>4 : int(r)>>4+1])
				w.raw(digits[int(r)&15 : int(r)&15+1])
			} else {
				w.raw(s[i : i+n])
			}
		}
		i += n
	}
	w.raw(`"`)
}
func (w *jsonBytes) number(n int64) { w.raw(strconv.FormatInt(n, 10)) }
func (w *jsonBytes) strings(values []string) {
	w.raw("[")
	for i, value := range values {
		if i > 0 {
			w.raw(",")
		}
		w.text(value)
	}
	w.raw("]")
}
func (w *jsonBytes) identity(id Identity) {
	w.raw(`{"size":`)
	w.number(id.Size)
	w.raw(`,"sha256":`)
	w.text(id.SHA256)
	w.raw("}")
}
func measure(limit int, write func(*jsonBytes)) (int, error) {
	w := &jsonBytes{limit: limit}
	write(w)
	return w.size, w.err
}
func emit(size int, write func(*jsonBytes)) ([]byte, error) {
	w := &jsonBytes{data: make([]byte, 0, size), limit: size, emit: true}
	write(w)
	if w.err != nil {
		return nil, w.err
	}
	if w.size != size {
		return nil, reject("encoding", "changed_during_projection")
	}
	return w.data, nil
}

// The native adapter has not copied effective argv yet. Count the name and
// borrowed operands directly, without constructing an appended argument slice.
func writeEffectiveArgv(w *jsonBytes, step PlanStep) {
	w.raw("[")
	w.text(step.Name)
	for _, arg := range step.Argv {
		w.raw(",")
		w.text(arg)
	}
	w.raw("]\n")
}

func writePlan(w *jsonBytes, p Plan) {
	w.raw(`{"schema":`)
	w.number(int64(p.Schema))
	w.raw(`,"status":`)
	w.text(p.Status)
	w.raw(`,"package":`)
	w.text(p.Package)
	w.raw(`,"target":`)
	w.text(p.Target)
	w.raw(`,"inputs":`)
	w.strings(p.Inputs)
	w.raw(`,"outputs":`)
	w.strings(p.Outputs)
	w.raw(`,"tools":`)
	w.strings(p.Tools)
	w.raw(`,"phases":[`)
	for i, phase := range p.Phases {
		if i > 0 {
			w.raw(",")
		}
		w.raw(`{"name":`)
		w.text(phase.Name)
		w.raw(`,"depends_on":`)
		w.strings(phase.DependsOn)
		w.raw(`,"inputs":`)
		w.strings(phase.Inputs)
		w.raw(`,"outputs":`)
		w.strings(phase.Outputs)
		w.raw(`,"steps":[`)
		for j, step := range phase.Steps {
			if j > 0 {
				w.raw(",")
			}
			w.raw(`{"kind":`)
			w.text(step.Kind)
			w.raw(`,"name":`)
			w.text(step.Name)
			w.raw(`,"argv":`)
			w.strings(step.Argv)
			w.raw("}")
		}
		w.raw("]}")
	}
	w.raw("]}\n")
}

func writeSnapshot(w *jsonBytes, s Snapshot) {
	w.raw(`{"schema":`)
	w.text(s.Schema)
	w.raw(`,"profile":`)
	w.text(s.Profile)
	w.raw(`,"platform":{"os":`)
	w.text(s.Platform.OS)
	w.raw(`,"arch":`)
	w.text(s.Platform.Arch)
	w.raw(`},"package":`)
	w.text(s.Package)
	w.raw(`,"target":`)
	w.text(s.Target)
	w.raw(`,"frozen_build":`)
	w.identity(s.FrozenBuild)
	w.raw(`,"expanded_plan":`)
	w.identity(s.ExpandedPlan)
	w.raw(`,"source_files":[`)
	for i, file := range s.SourceFiles {
		if i > 0 {
			w.raw(",")
		}
		w.raw(`{"path":`)
		w.text(file.Path)
		w.raw(`,"size":`)
		w.number(file.Size)
		w.raw(`,"sha256":`)
		w.text(file.SHA256)
		w.raw("}")
	}
	w.raw(`],"runner":{"size":`)
	w.number(s.Runner.Size)
	w.raw(`,"sha256":`)
	w.text(s.Runner.SHA256)
	w.raw(`,"mode":`)
	w.number(int64(s.Runner.Mode))
	w.raw(`},"tools":[`)
	for i, tool := range s.Tools {
		if i > 0 {
			w.raw(",")
		}
		w.raw(`{"name":`)
		w.text(tool.Name)
		w.raw(`,"size":`)
		w.number(tool.Size)
		w.raw(`,"sha256":`)
		w.text(tool.SHA256)
		w.raw(`,"mode":`)
		w.number(int64(tool.Mode))
		w.raw("}")
	}
	w.raw(`],"phases":[`)
	for i, phase := range s.Phases {
		if i > 0 {
			w.raw(",")
		}
		w.raw(`{"name":`)
		w.text(phase.Name)
		w.raw(`,"source_inputs":[`)
		for j, input := range phase.SourceInputs {
			if j > 0 {
				w.raw(",")
			}
			w.raw(`{"path":`)
			w.text(input.Path)
			w.raw(`,"mode":`)
			w.number(int64(input.Mode))
			w.raw("}")
		}
		w.raw(`],"product_inputs":[`)
		for j, input := range phase.ProductInputs {
			if j > 0 {
				w.raw(",")
			}
			w.raw(`{"path":`)
			w.text(input.Path)
			w.raw(`,"size":`)
			w.number(input.Size)
			w.raw(`,"sha256":`)
			w.text(input.SHA256)
			w.raw(`,"mode":`)
			w.number(int64(input.Mode))
			w.raw("}")
		}
		w.raw(`],"steps":[`)
		for j, step := range phase.Steps {
			if j > 0 {
				w.raw(",")
			}
			w.raw(`{"index":`)
			w.number(int64(step.Index))
			w.raw(`,"kind":`)
			w.text(step.Kind)
			w.raw(`,"name":`)
			w.text(step.Name)
			w.raw(`,"argv":`)
			w.identity(step.Argv)
			w.raw(`,"cwd":`)
			w.identity(step.Cwd)
			if step.Kind == "tool" {
				w.raw(`,"action":`)
				w.text(step.Action)
				w.raw(`,"configuration":`)
				w.identity(*step.Configuration)
			}
			w.raw("}")
		}
		w.raw("]}")
	}
	w.raw("]}")
}

func writeReceipt(w *jsonBytes, s Snapshot, snapshotSHA string) {
	w.raw(`{"schema":`)
	w.text(ReceiptSchema)
	w.raw(`,"package":`)
	w.text(s.Package)
	w.raw(`,"target":`)
	w.text(s.Target)
	w.raw(`,"build_steps":`)
	w.number(int64(len(s.Phases[0].Steps)))
	w.raw(`,"test_steps":`)
	w.number(int64(len(s.Phases[1].Steps)))
	w.raw(`,"tools":[`)
	for i, tool := range s.Tools {
		if i > 0 {
			w.raw(",")
		}
		w.raw(`{"name":`)
		w.text(tool.Name)
		w.raw(`,"sha256":`)
		w.text(tool.SHA256)
		w.raw("}")
	}
	w.raw(`],"outputs":[`)
	for i, output := range s.Phases[1].ProductInputs {
		if i > 0 {
			w.raw(",")
		}
		w.raw(`{"path":`)
		w.text(output.Path)
		w.raw(`,"size":`)
		w.number(output.Size)
		w.raw(`,"sha256":`)
		w.text(output.SHA256)
		w.raw("}")
	}
	w.raw(`],"snapshot":`)
	writeSnapshot(w, s)
	w.raw(`,"snapshot_sha256":`)
	w.text(snapshotSHA)
	w.raw("}\n")
}
