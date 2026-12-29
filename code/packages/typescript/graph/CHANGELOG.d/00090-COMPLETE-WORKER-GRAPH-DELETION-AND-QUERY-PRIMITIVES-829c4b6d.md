- Add `WorkerGraph` remove-node/remove-edge and has-node/has-edge/edge-weight
  requests with worker-owned state, detached reads, and revisions only for
  successful mutations. Verify both graph representations with independent
  model and replay histories, mixed logical calls, and a packed consumer.
