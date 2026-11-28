package storageexclusivedevice

import (
	"context"
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
)

// RecoverableGate is an opt-in exclusive device gate that blocks foreground
// operations after a failed or uncertain device effect until recovery succeeds.
// Its binding and fence are accessed only while permit is held.
type RecoverableGate struct {
	device   blockdevicecontract.Device
	geometry blockdevicecontract.Geometry
	permit   chan struct{}
	fenced   bool
}

// ErrRecoveryRequired means a prior device effect needs recovery before the
// gate can admit another foreground operation.
var ErrRecoveryRequired = errors.New("device recovery is required")

// OpenRecoverable validates and retains the exact device without performing
// block I/O. The returned gate initially admits foreground work.
func OpenRecoverable(device blockdevicecontract.Device) (*RecoverableGate, error) {
	gate, err := Open(device)
	if err != nil {
		return nil, err
	}
	return &RecoverableGate{
		device:   gate.device,
		geometry: gate.geometry,
		permit:   gate.permit,
	}, nil
}

// Run invokes one foreground operation under the exclusive permit. It fences
// the gate if an attempted write or flush fails, or if an operation that made
// an effect attempt returns an error or panics.
func (gate *RecoverableGate) Run(ctx context.Context, operation Operation) error {
	if nilInterface(ctx) {
		return ErrContext
	}
	if gate == nil || gate.permit == nil {
		return ErrGate
	}
	if operation == nil {
		return ErrOperation
	}
	if err := acquirePermit(ctx, gate.permit); err != nil {
		return err
	}
	defer releasePermit(gate.permit)

	device := gate.device
	if nilInterface(device) {
		return ErrGate
	}
	if gate.fenced {
		return ErrRecoveryRequired
	}

	tracked := &effectTrackingDevice{inner: device}
	var operationErr error
	returned := false
	func() {
		defer func() {
			if !returned && tracked.attempted() {
				gate.fenced = true
			}
		}()
		operationErr = operation(ctx, tracked)
		returned = true
	}()

	attempted, effectErr := tracked.result()
	if effectErr != nil || (attempted && operationErr != nil) {
		gate.fenced = true
	}
	if operationErr != nil {
		return operationErr
	}
	return effectErr
}

// Recover keeps the same permit across restart, candidate admission and
// recovery. The old binding remains published and fenced unless recovery
// completes successfully.
func (gate *RecoverableGate) Recover(ctx context.Context, restart Replacement, recovery Operation) error {
	if nilInterface(ctx) {
		return ErrContext
	}
	if gate == nil || gate.permit == nil {
		return ErrGate
	}
	if nilInterface(restart) || recovery == nil {
		return ErrOperation
	}
	if err := acquirePermit(ctx, gate.permit); err != nil {
		return err
	}
	defer releasePermit(gate.permit)

	current := gate.device
	if nilInterface(current) {
		return ErrGate
	}
	proposed, err := restart(ctx, current)
	if err != nil {
		return err
	}
	if err := admitReplacement(gate.geometry, proposed); err != nil {
		return err
	}
	gate.fenced = true
	if err := recovery(ctx, proposed); err != nil {
		return err
	}
	gate.device = proposed
	gate.fenced = false
	return nil
}

// effectTrackingDevice records attempts before forwarding to the device so an
// error or panic from a lower effect cannot be mistaken for a read-only result.
// The callback contract is sequential, and the gate holds permit throughout.
type effectTrackingDevice struct {
	inner        blockdevicecontract.Device
	wasAttempted bool
	firstError   error
}

func (device *effectTrackingDevice) Geometry() blockdevicecontract.Geometry {
	return device.inner.Geometry()
}

func (device *effectTrackingDevice) ReadBlock(id int64) ([]byte, error) {
	return device.inner.ReadBlock(id)
}

func (device *effectTrackingDevice) WriteBlock(id int64, data []byte) error {
	device.markAttempt()
	err := device.inner.WriteBlock(id, data)
	device.recordError(err)
	return err
}

func (device *effectTrackingDevice) Flush() error {
	device.markAttempt()
	err := device.inner.Flush()
	device.recordError(err)
	return err
}

func (device *effectTrackingDevice) markAttempt() {
	device.wasAttempted = true
}

func (device *effectTrackingDevice) recordError(err error) {
	if err == nil {
		return
	}
	if device.firstError == nil {
		device.firstError = err
	}
}

func (device *effectTrackingDevice) attempted() bool {
	return device.wasAttempted
}

func (device *effectTrackingDevice) result() (bool, error) {
	return device.wasAttempted, device.firstError
}
