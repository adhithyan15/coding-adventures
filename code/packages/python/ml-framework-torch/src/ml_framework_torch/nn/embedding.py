"""
================================================================
EMBEDDING — LOOKUP TABLE FOR DISCRETE TOKENS
================================================================

An Embedding layer converts discrete integer tokens (like word IDs)
into dense vector representations. It's essentially a lookup table:

    Token ID  →  Vector
    0         →  [0.12, -0.34, 0.56, ...]
    1         →  [-0.78, 0.91, 0.23, ...]
    ...

=== How It Works ===

The embedding is stored as a weight matrix of shape (num_embeddings, embedding_dim).
Looking up token i is simply extracting row i from this matrix.

    vocab_size = 10000      # number of unique tokens
    embed_dim = 256         # size of each embedding vector

    embed = Embedding(vocab_size, embed_dim)
    # embed.weight has shape (10000, 256)

    token_ids = [5, 42, 7]  # three tokens
    vectors = embed(token_ids)  # shape: (3, 256)

=== Why Embeddings Are Learned ===

The embedding vectors are Parameters — they're updated by backprop
during training. The network learns to place similar words close
together in the embedding space:

    king - man + woman ≈ queen   (the famous Word2Vec example)

================================================================
"""

from __future__ import annotations

import math

from ml_framework_core import Function, Parameter, Tensor

from .module import Module


class _EmbeddingLookup(Function):
    """A differentiable lookup whose reverse pass scatter-adds row gradients.

    The indices are discrete values, so only the table is differentiable.
    Saving a tuple of validated indices makes backward independent of later
    edits to the caller's mutable ``indices.data`` list.
    """

    def forward(
        self,
        weight: Tensor,
        indices: Tensor,
        num_embeddings: int,
        embedding_dim: int,
    ) -> Tensor:
        selected: list[int] = []
        for value in indices.data:
            if isinstance(value, bool):
                raise ValueError(  # noqa: TRY004 - NN52 requires ValueError for invalid indices
                    f"Token index {value!r} is not a finite integer"
                )
            if isinstance(value, int):
                # Python integers are exact and finite, even when they are too
                # large to convert to a machine float; range-check them below.
                index = value
            elif isinstance(value, float):
                if not math.isfinite(value) or not value.is_integer():
                    raise ValueError(
                        f"Token index {value!r} is not a finite integer"
                    )
                index = int(value)
            else:
                raise ValueError(  # noqa: TRY004 - NN52 requires ValueError for invalid indices
                    f"Token index {value!r} is not a finite integer"
                )
            if index < 0 or index >= num_embeddings:
                raise IndexError(
                    f"Token index {index} out of range [0, {num_embeddings})"
                )
            selected.append(index)

        self.save_for_backward(weight)
        self.saved_metadata["indices"] = tuple(selected)
        result: list[float] = []
        for index in selected:
            row_start = index * embedding_dim
            result.extend(weight.data[row_start : row_start + embedding_dim])
        return Tensor(result, (len(selected), embedding_dim), device=indices.device)

    def backward(self, grad_output: Tensor) -> tuple[Tensor | None, ...]:
        (weight,) = self.saved_tensors
        indices: tuple[int, ...] = self.saved_metadata["indices"]
        weight_grad = Tensor(
            [0.0] * weight.numel,
            weight.shape,
            device=weight.device,
        )
        embedding_dim = weight.shape[1]
        for row, index in enumerate(indices):
            weight_start = index * embedding_dim
            output_start = row * embedding_dim
            for column in range(embedding_dim):
                weight_grad.data[weight_start + column] += grad_output.data[
                    output_start + column
                ]
        return (
            weight_grad if weight.requires_grad else None,
            None,
            None,
            None,
        )


class Embedding(Module):
    """Lookup table mapping integer indices to dense vectors.

    Args:
        num_embeddings: Size of the vocabulary (number of unique tokens)
        embedding_dim: Size of each embedding vector

    Input: list of integer token IDs (or a 1-D Tensor of indices)
    Output: Tensor of shape (len(indices), embedding_dim)

    Example:
        embed = Embedding(1000, 64)  # 1000 tokens, 64-dim vectors
        # Look up embeddings for tokens [5, 10, 15]
        indices = Tensor.from_list([5.0, 10.0, 15.0])
        vectors = embed(indices)  # shape: (3, 64)
    """

    def __init__(self, num_embeddings: int, embedding_dim: int) -> None:
        super().__init__()
        if (
            type(num_embeddings) is not int
            or type(embedding_dim) is not int
            or num_embeddings <= 0
            or embedding_dim <= 0
        ):
            raise ValueError("num_embeddings and embedding_dim must be positive integers")
        object.__setattr__(self, "num_embeddings", num_embeddings)
        object.__setattr__(self, "embedding_dim", embedding_dim)

        # The embedding weight matrix: each row is one token's vector
        # Initialized with random normal values (standard practice)
        self.weight = Parameter(Tensor.randn(num_embeddings, embedding_dim))

    def forward(self, indices: Tensor) -> Tensor:
        """Look up embedding vectors for the given token indices.

        Args:
            indices: 1-D Tensor of integer token IDs

        Returns:
            2-D Tensor of shape (num_indices, embedding_dim)

        Each index i selects row i from self.weight:
            output[k] = self.weight[indices[k]]
        """
        if indices.ndim != 1:
            raise ValueError(f"Embedding expects 1-D indices, got {indices.ndim}-D")

        return _EmbeddingLookup.apply(
            self.weight,
            indices,
            self.num_embeddings,
            self.embedding_dim,
        )

    def __repr__(self) -> str:
        return f"Embedding({self.num_embeddings}, {self.embedding_dim})"
