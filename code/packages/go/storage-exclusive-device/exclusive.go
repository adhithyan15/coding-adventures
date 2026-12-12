// Package storageexclusivedevice holds a sequential block device for one whole
// storage operation, including its reads, writes and durability barrier.
package storageexclusivedevice

import (
	"context"
	"errors"
	"reflect"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
)

// Gate owns one device binding and permits at most one operation at a time.
// The binding and its replacement are accessed only while permit is held.
type Gate struct {
	device   blockdevicecontract.Device
	geometry blockdevicecontract.Geometry
	permit   chan struct{}
}

// Operation performs a complete storage action while the gate owns the device.
type Operation func(context.Context, blockdevicecontract.Device) error

// Replacement obtains a fresh view of the same storage while the gate is held.
type Replacement func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error)

var (
	ErrDevice              = errors.New("a non-nil block device is required")
	ErrContext             = errors.New("a non-nil context is required")
	ErrGate                = errors.New("gate is nil or uninitialized")
	ErrOperation           = errors.New("operation is nil")
	ErrReplacementGeometry = errors.New("replacement device geometry differs from the opened device")
)

// Open validates and retains the exact device without performing block I/O.
func Open(device blockdevicecontract.Device) (*Gate, error) {
	if nilInterface(device) {
		return nil, ErrDevice
	}
	geometry := device.Geometry()
	if err := geometry.Validate(); err != nil {
		return nil, err
	}
	permit := make(chan struct{}, 1)
	permit <- struct{}{}
	return &Gate{device: device, geometry: geometry, permit: permit}, nil
}

// Run calls operation with exclusive access and releases the permit on return
// or panic. Context cancellation while waiting or immediately after acquisition
// prevents callback entry and returns the exact context error.
func (gate *Gate) Run(ctx context.Context, operation Operation) error {
	if nilInterface(ctx) {
		return ErrContext
	}
	if gate == nil || gate.permit == nil {
		return ErrGate
	}
	if operation == nil {
		return ErrOperation
	}
	if err := gate.acquire(ctx); err != nil {
		return err
	}
	defer gate.release()
	device := gate.device
	if nilInterface(device) {
		return ErrGate
	}
	return operation(ctx, device)
}

// Replace runs one replacement callback under the same exclusive interval as
// Run. The new device becomes visible only after its type and geometry pass
// admission; callback errors and panics leave the current binding unchanged.
func (gate *Gate) Replace(ctx context.Context, replacement Replacement) error {
	if nilInterface(ctx) {
		return ErrContext
	}
	if gate == nil || gate.permit == nil {
		return ErrGate
	}
	if nilInterface(replacement) {
		return ErrOperation
	}
	if err := gate.acquire(ctx); err != nil {
		return err
	}
	defer gate.release()

	current := gate.device
	if nilInterface(current) {
		return ErrGate
	}
	proposed, err := replacement(ctx, current)
	if err != nil {
		return err
	}
	if err := admitReplacement(gate.geometry, proposed); err != nil {
		return err
	}
	gate.device = proposed
	return nil
}

func admitReplacement(geometry blockdevicecontract.Geometry, proposed blockdevicecontract.Device) error {
	if nilInterface(proposed) {
		return ErrDevice
	}
	actual := proposed.Geometry()
	if err := actual.Validate(); err != nil {
		return err
	}
	if actual != geometry {
		return ErrReplacementGeometry
	}
	return nil
}

func (gate *Gate) acquire(ctx context.Context) error {
	return acquirePermit(ctx, gate.permit)
}

func acquirePermit(ctx context.Context, permit chan struct{}) error {
	if err := ctx.Err(); err != nil {
		return err
	}
	select {
	case <-permit:
	case <-ctx.Done():
		return ctx.Err()
	}
	if err := ctx.Err(); err != nil {
		releasePermit(permit)
		return err
	}
	return nil
}

func (gate *Gate) release() {
	releasePermit(gate.permit)
}

func releasePermit(permit chan struct{}) {
	permit <- struct{}{}
}

func nilInterface(value any) bool {
	if value == nil {
		return true
	}
	reflected := reflect.ValueOf(value)
	switch reflected.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return reflected.IsNil()
	default:
		return false
	}
}
