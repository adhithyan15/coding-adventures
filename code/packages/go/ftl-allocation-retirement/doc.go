// Package ftlallocationretirement keeps factory-bad, draining, and retired
// NAND blocks permanently outside future allocation while preserving the
// readable state of their existing pages for a later evacuation controller.
// The immutable ledger owns its status table and derives detached page masks.
package ftlallocationretirement
