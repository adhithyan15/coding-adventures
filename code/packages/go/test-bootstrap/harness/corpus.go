package harness

import (
	"fmt"
	"slices"

	"github.com/adhithyan15/coding-adventures/code/packages/go/test-bootstrap/prng"
	"github.com/adhithyan15/coding-adventures/code/packages/go/test-bootstrap/tfv"
)

// SelfCorpusCaseCount is the number of test cases in
// code/specs/fixtures/test-bootstrap-v1/cases.tfv.
const SelfCorpusCaseCount = 85

// EvaluateSelfCorpus parses a TFV v1 test-bootstrap-v1 document and builds a
// runnable Suite containing one test per record.
func EvaluateSelfCorpus(tfvText string) (*Suite, error) {
	records, err := tfv.ParseFile(tfvText)
	if err != nil {
		return nil, err
	}
	return BuildSelfCorpusSuite(records), nil
}

// BuildSelfCorpusSuite converts parsed TFV records into a Suite whose tests
// evaluate each record via CheckSelfCorpusRecord.
func BuildSelfCorpusSuite(records []tfv.Record) *Suite {
	suite := NewSuite()
	for _, rec := range records {
		r := rec
		suite.Add(r.ID, func(ctx *Ctx) Verdict {
			return CheckSelfCorpusRecord(ctx, r)
		})
	}
	return suite
}

// CheckSelfCorpusRecord evaluates one record of the test-bootstrap-v1 corpus
// (TF01 section 4) against ctx, prng, tfv, and IsRegisteredFailureID.
func CheckSelfCorpusRecord(ctx *Ctx, record tfv.Record) Verdict {
	op, err := recordText(record, "op")
	if err != nil {
		return Fail(FailureCorpusMalformed, err.Error())
	}
	switch op {
	case "deep_equal":
		actual, err := recordField(record, "actual")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		expected, err := recordField(record, "expected")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		return expectCorpusVerdict(record, ctx.DeepEqual(actual, expected))

	case "error_is":
		raisedVal, err := recordField(record, "raised")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		var raised *string
		switch raisedVal.Kind() {
		case tfv.KindNull:
			raised = nil
		case tfv.KindText:
			txt, _ := raisedVal.AsText()
			raised = &txt
		default:
			return Fail(FailureCorpusMalformed, "raised must be null or text")
		}
		expectedID, err := recordText(record, "expected")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		return expectCorpusVerdict(record, ctx.ErrorIs(raised, expectedID))

	case "failure_id_valid":
		input, err := recordText(record, "input")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		validVal, err := recordField(record, "valid")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		want, ok := validVal.AsBool()
		if !ok {
			return Fail(FailureCorpusMalformed, "valid must be bool")
		}
		got := IsRegisteredFailureID(input)
		return corpusAgree(got == want, fmt.Sprintf("failure_id %q valid=%v, want %v", input, got, want))

	case "splitmix64":
		seed, err := recordUint64(record, "seed")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		wantList, err := recordUint64List(record, "outputs")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		rng := prng.New(seed)
		got := make([]uint64, len(wantList))
		for i := range wantList {
			got[i] = rng.NextU64()
		}
		return corpusAgree(slices.Equal(got, wantList), fmt.Sprintf("outputs mismatch: got %v", got))

	case "fnv1a64":
		inputVal, err := recordField(record, "input")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		inputBytes, ok := inputVal.AsBytes()
		if !ok {
			return Fail(FailureCorpusMalformed, "input must be bytes")
		}
		want, err := recordUint64(record, "hash")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		got := prng.FNV1a64(inputBytes)
		return corpusAgree(got == want, fmt.Sprintf("got %016x, want %016x", got, want))

	case "shuffle":
		seed, err := recordUint64(record, "seed")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		ids, err := recordTextList(record, "ids")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		want, err := recordTextList(record, "order")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		got := prng.ShuffleOrder(seed, ids)
		return corpusAgree(slices.Equal(got, want), fmt.Sprintf("order mismatch: got %v", got))

	case "sub_seed":
		seed, err := recordUint64(record, "seed")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		testID, err := recordText(record, "test_id")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		want, err := recordUint64(record, "sub_seed")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		got := prng.SubSeed(seed, testID)
		return corpusAgree(got == want, fmt.Sprintf("got %d, want %d", got, want))

	case "tfv_reject":
		text, err := recordText(record, "text")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		if _, err := tfv.ParseFile(text); err == nil {
			return Fail(FailureCorpusMismatch, "the parser accepted a text it must reject")
		}
		return Pass()

	default:
		return Fail(FailureCorpusMalformed, fmt.Sprintf("unknown op %q", op))
	}
}

func expectCorpusVerdict(record tfv.Record, got Verdict) Verdict {
	want, err := recordText(record, "verdict")
	if err != nil {
		return Fail(FailureCorpusMalformed, err.Error())
	}
	var matches bool
	switch want {
	case "pass":
		matches = got.Passed
	case "fail":
		expectedID, err := recordText(record, "failure_id")
		if err != nil {
			return Fail(FailureCorpusMalformed, err.Error())
		}
		matches = !got.Passed && got.FailureID == expectedID
	default:
		return Fail(FailureCorpusMalformed, fmt.Sprintf("verdict must be pass or fail, got %q", want))
	}
	if matches {
		return Pass()
	}
	said := "pass"
	if !got.Passed {
		said = fmt.Sprintf("fail (%s: %s)", got.FailureID, got.Message)
	}
	return Fail(FailureCorpusMismatch, fmt.Sprintf("disagrees with the corpus: corpus expects %s, the core said %s", want, said))
}

func corpusAgree(ok bool, detail string) Verdict {
	if ok {
		return Pass()
	}
	return Fail(FailureCorpusMismatch, "disagrees with the corpus: "+detail)
}

func recordField(record tfv.Record, name string) (tfv.Value, error) {
	v, ok := record.Field(name)
	if !ok {
		return tfv.Value{}, fmt.Errorf("missing field %q", name)
	}
	return v, nil
}

func recordText(record tfv.Record, name string) (string, error) {
	v, err := recordField(record, name)
	if err != nil {
		return "", err
	}
	txt, ok := v.AsText()
	if !ok {
		return "", fmt.Errorf("%s must be text", name)
	}
	return txt, nil
}

func recordUint64(record tfv.Record, name string) (uint64, error) {
	v, err := recordField(record, name)
	if err != nil {
		return 0, err
	}
	u, ok := v.AsUint64()
	if !ok {
		return 0, fmt.Errorf("%s must be a u64", name)
	}
	return u, nil
}

func recordUint64List(record tfv.Record, name string) ([]uint64, error) {
	v, err := recordField(record, name)
	if err != nil {
		return nil, err
	}
	items, ok := v.AsList()
	if !ok {
		return nil, fmt.Errorf("%s must be a list", name)
	}
	out := make([]uint64, len(items))
	for i, item := range items {
		u, ok := item.AsUint64()
		if !ok {
			return nil, fmt.Errorf("%s[%d] must be a u64", name, i)
		}
		out[i] = u
	}
	return out, nil
}

func recordTextList(record tfv.Record, name string) ([]string, error) {
	v, err := recordField(record, name)
	if err != nil {
		return nil, err
	}
	items, ok := v.AsList()
	if !ok {
		return nil, fmt.Errorf("%s must be a list", name)
	}
	out := make([]string, len(items))
	for i, item := range items {
		txt, ok := item.AsText()
		if !ok {
			return nil, fmt.Errorf("%s[%d] must be text", name, i)
		}
		out[i] = txt
	}
	return out, nil
}
