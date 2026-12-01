package hddreadworkload

import (
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hdddispatchselection "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-dispatch-selection"
	hddgeometry "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry"
	hddseektiming "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-seek-timing"
	storageioqueuestate "github.com/adhithyan15/coding-adventures/code/packages/go/storage-io-queue-state"
)

const modelMaxTick uint64 = 9_007_199_254_740_991

func modelBlockCount(geometry hddgeometry.Geometry) (int64, bool) {
	if geometry.Cylinders <= 0 || geometry.Surfaces <= 0 || geometry.SectorsPerTrack <= 0 {
		return 0, false
	}
	const maximum = int64(modelMaxTick)
	if geometry.Cylinders > maximum/geometry.Surfaces {
		return 0, false
	}
	tracks := geometry.Cylinders * geometry.Surfaces
	if tracks > maximum/geometry.SectorsPerTrack {
		return 0, false
	}
	return tracks * geometry.SectorsPerTrack, true
}

func modelPlan(geometry hddgeometry.Geometry, current hddseektiming.State, block int64) (hddseektiming.Result, error) {
	count, ok := modelBlockCount(geometry)
	if !ok {
		return hddseektiming.Result{}, blockdevicecontract.ErrInvalidGeometry
	}
	if block < 0 || block >= count {
		return hddseektiming.Result{}, blockdevicecontract.ErrInvalidBlock
	}
	track := block / geometry.SectorsPerTrack
	address := hddgeometry.Address{
		Cylinder: track / geometry.Surfaces,
		Surface:  track % geometry.Surfaces,
		Sector:   block % geometry.SectorsPerTrack,
	}
	if current.HeadCylinder < 0 || current.HeadCylinder >= geometry.Cylinders {
		return hddseektiming.Result{}, hddseektiming.ErrHeadCylinder
	}
	if current.Tick > modelMaxTick {
		return hddseektiming.Result{}, hddseektiming.ErrClockOverflow
	}
	distance := address.Cylinder - current.HeadCylinder
	if distance < 0 {
		distance = -distance
	}
	seek := uint64(distance) * 3
	remaining := modelMaxTick - current.Tick
	if seek > remaining {
		return hddseektiming.Result{}, hddseektiming.ErrClockOverflow
	}
	period := uint64(geometry.SectorsPerTrack)
	phase := (current.Tick%period + seek%period) % period
	var rotation uint64
	if uint64(address.Sector) >= phase {
		rotation = uint64(address.Sector) - phase
	} else {
		rotation = period - (phase - uint64(address.Sector))
	}
	remainingAfterSeek := remaining - seek
	if rotation >= remainingAfterSeek {
		return hddseektiming.Result{}, hddseektiming.ErrClockOverflow
	}
	total := seek + rotation + 1
	return hddseektiming.Result{
		Target: address, End: hddseektiming.State{HeadCylinder: address.Cylinder, Tick: current.Tick + total},
		SeekTicks: seek, RotationTicks: rotation, TransferTicks: 1, TotalTicks: total,
	}, nil
}

func modelChoose(geometry hddgeometry.Geometry, current hddseektiming.State, policy hdddispatchselection.Policy, pending []Request) (int, hddseektiming.Result, error) {
	if len(pending) == 0 {
		return 0, hddseektiming.Result{}, hdddispatchselection.ErrPending
	}
	if policy == hdddispatchselection.FIFO {
		plan, err := modelPlan(geometry, current, pending[0].Block)
		return 0, plan, err
	}
	selected := -1
	var selectedPlan hddseektiming.Result
	for index, request := range pending {
		plan, err := modelPlan(geometry, current, request.Block)
		if errors.Is(err, hddseektiming.ErrClockOverflow) {
			continue
		}
		if err != nil {
			return 0, hddseektiming.Result{}, err
		}
		if selected < 0 || plan.TotalTicks < selectedPlan.TotalTicks {
			selected, selectedPlan = index, plan
		}
	}
	if selected < 0 {
		return 0, hddseektiming.Result{}, hddseektiming.ErrClockOverflow
	}
	return selected, selectedPlan, nil
}

func modelRun(geometry hddgeometry.Geometry, policy hdddispatchselection.Policy, requests []Request) (Report, error) {
	if policy != hdddispatchselection.FIFO && policy != hdddispatchselection.ShortestService {
		return Report{}, hdddispatchselection.ErrPolicy
	}
	if len(requests) > storageioqueuestate.MaxDepth {
		return Report{}, ErrWorkloadSize
	}
	count, valid := modelBlockCount(geometry)
	if !valid {
		return Report{}, blockdevicecontract.ErrInvalidGeometry
	}
	seen := make(map[uint64]bool, len(requests))
	for index, request := range requests {
		if request.ID == 0 || request.ID > 9_007_199_254_740_991 {
			return Report{}, &RequestError{Index: index, Cause: storageioqueuestate.ErrRequestID}
		}
		if seen[request.ID] {
			return Report{}, &RequestError{Index: index, Cause: storageioqueuestate.ErrDuplicate}
		}
		seen[request.ID] = true
		if request.Block < 0 || request.Block >= count {
			return Report{}, &RequestError{Index: index, Cause: blockdevicecontract.ErrInvalidBlock}
		}
	}
	if len(requests) == 0 {
		return Report{}, nil
	}
	pending := append([]Request(nil), requests...)
	current := hddseektiming.State{}
	serviced := make([]Service, 0, len(requests))
	for len(pending) > 0 {
		index, plan, err := modelChoose(geometry, current, policy, pending)
		if err != nil {
			return Report{Serviced: serviced, Final: current}, err
		}
		request := pending[index]
		serviced = append(serviced, Service{Request: request, Wait: current.Tick, Timing: plan})
		current = plan.End
		pending = append(pending[:index], pending[index+1:]...)
	}
	return Report{Serviced: serviced, Final: current}, nil
}

func compareWithModel(t *testing.T, geometry hddgeometry.Geometry, policy hdddispatchselection.Policy, requests []Request) {
	t.Helper()
	got, gotErr := Run(geometry, policy, requests)
	want, wantErr := modelRun(geometry, policy, requests)
	errMatch := sameError(gotErr, wantErr)
	reportMatch := reflect.DeepEqual(got, want)
	if !errMatch || !reportMatch {
		t.Fatalf("Run mismatch for policy=%d requests=%+v: got (%+v,%T:%v), want (%+v,%T:%v), err-match=%v report-match=%v", policy, requests, got, gotErr, gotErr, want, wantErr, wantErr, errMatch, reportMatch)
	}
}

func sameError(got, want error) bool {
	if got == nil || want == nil {
		return got == nil && want == nil
	}
	var gotRequest, wantRequest *RequestError
	gotIsRequest := errors.As(got, &gotRequest)
	wantIsRequest := errors.As(want, &wantRequest)
	if gotIsRequest || wantIsRequest {
		return gotRequest != nil && wantRequest != nil && gotRequest.Index == wantRequest.Index && sameError(gotRequest.Cause, wantRequest.Cause)
	}
	return errors.Is(got, want) && errors.Is(want, got)
}

func TestIndependentTraceModelAcrossPolicies(t *testing.T) {
	workloads := []struct {
		geometry hddgeometry.Geometry
		requests []Request
	}{
		{hddgeometry.Geometry{Cylinders: 4, Surfaces: 2, SectorsPerTrack: 5}, []Request{{ID: 1, Block: 0}, {ID: 2, Block: 1}, {ID: 3, Block: 10}, {ID: 4, Block: 19}, {ID: 5, Block: 5}}},
		{hddgeometry.Geometry{Cylinders: 8, Surfaces: 3, SectorsPerTrack: 7}, []Request{{ID: 91, Block: 80}, {ID: 42, Block: 4}, {ID: 17, Block: 161}, {ID: 8, Block: 3}, {ID: 5, Block: 90}}},
		{hddgeometry.Geometry{Cylinders: 4, Surfaces: 2, SectorsPerTrack: 5}, []Request{{ID: 11, Block: 4}, {ID: 12, Block: 4}, {ID: 13, Block: 1}}},
	}
	for _, workload := range workloads {
		original := append([]Request(nil), workload.requests...)
		for _, policy := range []hdddispatchselection.Policy{hdddispatchselection.FIFO, hdddispatchselection.ShortestService} {
			compareWithModel(t, workload.geometry, policy, workload.requests)
			first, firstErr := Run(workload.geometry, policy, workload.requests)
			second, secondErr := Run(workload.geometry, policy, workload.requests)
			if !sameError(firstErr, secondErr) || !reflect.DeepEqual(first, second) {
				t.Fatalf("input replay differed under policy %d", policy)
			}
			if !reflect.DeepEqual(workload.requests, original) {
				t.Fatalf("Run changed caller requests: got %+v want %+v", workload.requests, original)
			}
		}
	}
}

func TestPreflightPrecedenceAndTypedRequestCauses(t *testing.T) {
	invalidGeometry := hddgeometry.Geometry{}
	oversized := make([]Request, storageioqueuestate.MaxDepth+1)
	if report, err := Run(invalidGeometry, hdddispatchselection.Policy(99), oversized); !errors.Is(err, hdddispatchselection.ErrPolicy) || !reflect.DeepEqual(report, Report{}) {
		t.Fatalf("policy precedence=(%+v,%v)", report, err)
	}
	if report, err := Run(invalidGeometry, hdddispatchselection.FIFO, oversized); !errors.Is(err, ErrWorkloadSize) || !reflect.DeepEqual(report, Report{}) {
		t.Fatalf("size precedence=(%+v,%v)", report, err)
	}
	if report, err := Run(invalidGeometry, hdddispatchselection.FIFO, []Request{{ID: 0, Block: -1}}); !errors.Is(err, blockdevicecontract.ErrInvalidGeometry) || !reflect.DeepEqual(report, Report{}) {
		t.Fatalf("geometry precedence=(%+v,%v)", report, err)
	}
	geometry := hddgeometry.Geometry{Cylinders: 2, Surfaces: 1, SectorsPerTrack: 4}
	tests := []struct {
		name     string
		requests []Request
		index    int
		cause    error
	}{
		{"id before block", []Request{{ID: 0, Block: -1}}, 0, storageioqueuestate.ErrRequestID},
		{"block address", []Request{{ID: 1, Block: -1}}, 0, blockdevicecontract.ErrInvalidBlock},
		{"duplicate before next block", []Request{{ID: 7, Block: 0}, {ID: 7, Block: 99}}, 1, storageioqueuestate.ErrDuplicate},
		{"late invalid address", []Request{{ID: 1, Block: 0}, {ID: 2, Block: 8}}, 1, blockdevicecontract.ErrInvalidBlock},
	}
	for _, test := range tests {
		requests := append([]Request(nil), test.requests...)
		report, err := Run(geometry, hdddispatchselection.FIFO, requests)
		var requestErr *RequestError
		if !errors.As(err, &requestErr) || requestErr.Index != test.index || !errors.Is(err, test.cause) || !reflect.DeepEqual(report, Report{}) {
			t.Fatalf("%s: report=(%+v,%v), RequestError=%#v", test.name, report, err, requestErr)
		}
		if !reflect.DeepEqual(requests, test.requests) {
			t.Fatalf("%s: request input mutated", test.name)
		}
	}
	if report, err := Run(geometry, hdddispatchselection.ShortestService, nil); err != nil || !reflect.DeepEqual(report, Report{}) {
		t.Fatalf("empty workload=(%+v,%v)", report, err)
	}
}

func TestSameBlockDistinctIDsRemainSeparate(t *testing.T) {
	geometry := hddgeometry.Geometry{Cylinders: 4, Surfaces: 2, SectorsPerTrack: 5}
	requests := []Request{{ID: 100, Block: 4}, {ID: 200, Block: 4}, {ID: 300, Block: 1}}
	for _, policy := range []hdddispatchselection.Policy{hdddispatchselection.FIFO, hdddispatchselection.ShortestService} {
		report, err := Run(geometry, policy, requests)
		if err != nil || len(report.Serviced) != len(requests) {
			t.Fatalf("policy %d: report=%+v err=%v", policy, report, err)
		}
		seen := map[uint64]bool{}
		for _, service := range report.Serviced {
			seen[service.Request.ID] = true
		}
		if !seen[100] || !seen[200] || !seen[300] {
			t.Fatalf("duplicate blocks lost an ID under policy %d: %+v", policy, report.Serviced)
		}
	}
}

func TestShortestServiceStableTieUsesFirstPending(t *testing.T) {
	geometry := hddgeometry.Geometry{Cylinders: 2, Surfaces: 2, SectorsPerTrack: 4}
	requests := []Request{{ID: 1, Block: 0}, {ID: 2, Block: 4}}
	firstPlan, firstErr := modelPlan(geometry, hddseektiming.State{}, requests[0].Block)
	secondPlan, secondErr := modelPlan(geometry, hddseektiming.State{}, requests[1].Block)
	if firstErr != nil || secondErr != nil || firstPlan.TotalTicks != secondPlan.TotalTicks {
		t.Fatalf("test candidates were not tied at selection time: %v %v / %+v %+v", firstErr, secondErr, firstPlan, secondPlan)
	}
	report, err := Run(geometry, hdddispatchselection.ShortestService, requests)
	if err != nil || len(report.Serviced) != 2 || report.Serviced[0].Request.ID != 1 || report.Serviced[1].Request.ID != 2 {
		t.Fatalf("stable tie order=(%+v,%v)", report, err)
	}
}

func TestLateFIFOOverflowAndShortestServiceOrder(t *testing.T) {
	maxCylinder := int64(modelMaxTick / 3)
	geometry := hddgeometry.Geometry{Cylinders: maxCylinder, Surfaces: 1, SectorsPerTrack: 3}
	requests := []Request{
		{ID: 1, Block: (maxCylinder-1)*3 + 1}, // near-ceiling A
		{ID: 2, Block: (maxCylinder - 2) * 3}, // near-ceiling B
	}
	copyBefore := append([]Request(nil), requests...)
	fifo, fifoErr := Run(geometry, hdddispatchselection.FIFO, requests)
	if !errors.Is(fifoErr, hddseektiming.ErrClockOverflow) || len(fifo.Serviced) != 1 || fifo.Serviced[0].Request.ID != 1 || fifo.Final != fifo.Serviced[0].Timing.End || fifo.Final.Tick != modelMaxTick-2 {
		t.Fatalf("FIFO late overflow=(%+v,%v)", fifo, fifoErr)
	}
	shortest, shortestErr := Run(geometry, hdddispatchselection.ShortestService, requests)
	if shortestErr != nil || len(shortest.Serviced) != 2 || shortest.Serviced[0].Request.ID != 2 || shortest.Serviced[1].Request.ID != 1 || shortest.Final.Tick != modelMaxTick-2 {
		t.Fatalf("shortest reordered completion=(%+v,%v)", shortest, shortestErr)
	}
	if !reflect.DeepEqual(requests, copyBefore) {
		t.Fatal("late clock path modified caller requests")
	}
	compareWithModel(t, geometry, hdddispatchselection.FIFO, requests)
	compareWithModel(t, geometry, hdddispatchselection.ShortestService, requests)
}

func TestShortestServiceDispatchesChosenIndexControl(t *testing.T) {
	geometry := hddgeometry.Geometry{Cylinders: 6, Surfaces: 1, SectorsPerTrack: 4}
	requests := []Request{{ID: 1, Block: 12}, {ID: 2, Block: 4}}
	report, err := Run(geometry, hdddispatchselection.ShortestService, requests)
	if err != nil || len(report.Serviced) != 2 || report.Serviced[0].Request.ID != 2 {
		t.Fatalf("shortest dispatch did not activate chosen index: %+v %v", report, err)
	}
}

func TestShortestServiceUsesRotationControl(t *testing.T) {
	geometry := hddgeometry.Geometry{Cylinders: 2, Surfaces: 1, SectorsPerTrack: 6}
	requests := []Request{{ID: 1, Block: 5}, {ID: 2, Block: 9}}
	near, nearErr := modelPlan(geometry, hddseektiming.State{}, requests[0].Block)
	far, farErr := modelPlan(geometry, hddseektiming.State{}, requests[1].Block)
	if nearErr != nil || farErr != nil || near.SeekTicks >= far.SeekTicks || near.TotalTicks <= far.TotalTicks {
		t.Fatalf("test candidates do not distinguish seek from full service: %+v/%v %+v/%v", near, nearErr, far, farErr)
	}
	report, err := Run(geometry, hdddispatchselection.ShortestService, requests)
	if err != nil || len(report.Serviced) != 2 || report.Serviced[0].Request.ID != 2 {
		t.Fatalf("full service time did not beat shorter seek: %+v %v", report, err)
	}
}

func FuzzHDDReadWorkloadAgainstIndependentModel(f *testing.F) {
	f.Add([]byte{4, 2, 5, 1, 0, 1, 1, 2, 2, 10})
	f.Add([]byte{8, 3, 7, 2, 5, 80, 1, 4, 3, 161, 2, 3})
	f.Add([]byte{2, 1, 4, 1, 9, 0, 2, 9, 4, 1})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 128 {
			input = input[:128]
		}
		if len(input) < 4 {
			return
		}
		geometry := hddgeometry.Geometry{
			Cylinders:       int64(input[0]%12) + 1,
			Surfaces:        int64(input[1]%4) + 1,
			SectorsPerTrack: int64(input[2]%8) + 1,
		}
		policy := hdddispatchselection.Policy(input[3]%3 + 1)
		requests := make([]Request, 0, (len(input)-4)/2)
		for offset := 4; offset+1 < len(input); offset += 2 {
			id := uint64(input[offset] % 6)
			block := int64(int8(input[offset+1]))
			requests = append(requests, Request{ID: id, Block: block})
			if len(requests) == 10 {
				break
			}
		}
		compareWithModel(t, geometry, policy, requests)
	})
}
