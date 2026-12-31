### Expose causal attention probabilities on request

- Add an [opt-in probability binding](../../../../specs/NN-native-batched-causal-attention.md) after context, with typed batch, query and key dimensions.
- Preserve the context-only graph and reuse its existing probability tensor, causal mask and input admission.
