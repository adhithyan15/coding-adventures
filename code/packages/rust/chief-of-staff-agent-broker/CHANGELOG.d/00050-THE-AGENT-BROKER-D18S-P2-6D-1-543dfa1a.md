- The agent broker (D18S P2.6d-1):
  - `LoadedKeys`: slot-table validation against the binding, then key
    loading with the old authority's rules;
  - `ChannelBroker`: Receive, Publish and Acknowledge, served with the
    agent's keys through `ChannelCallbacks`;
  - `FramedCallbacks`: those callbacks over stdin and stdout.
