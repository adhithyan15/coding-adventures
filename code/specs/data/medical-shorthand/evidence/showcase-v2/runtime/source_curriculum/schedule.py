"""Deterministic coverage before rehearsal; no original example can be starved.

The application supplies its NumPy implementation explicitly. The first block
is one permutation of all rows. The second is equally original/targeted draws.
Its identity and the current index suffice to resume the exact minibatch order.
"""
import core


def plan(np, base_count, target_count, tail_count, batch_size, seed):
    if (any(type(x) is not int for x in (base_count, target_count, tail_count, batch_size, seed))
            or not 128 <= base_count <= 2000000 or not 16 <= target_count <= 1000000
            or not 1 <= batch_size <= 128 or not 0 <= seed < 2**31 or tail_count < 0
            or tail_count % 2 or tail_count // 2 > min(base_count, target_count)
            or (base_count + target_count) % batch_size or tail_count % batch_size):
        raise core.Invalid("invalid complete-coverage curriculum plan")
    count = base_count + target_count
    first = np.random.default_rng(seed).permutation(count)
    tail = np.empty(tail_count, dtype=np.int64)
    tail[0::2] = np.random.default_rng(seed + 1).choice(base_count, tail_count // 2, replace=False)
    tail[1::2] = base_count + np.random.default_rng(seed + 2).choice(target_count, tail_count // 2, replace=False)
    order = np.concatenate((first, tail)).astype("<i8")
    return order, {"format": "complete_then_balanced_rehearsal_v1", "original_count": base_count,
                   "target_count": target_count, "tail_count": tail_count, "batch_size": batch_size,
                   "seed": seed, "coverage_step": count // batch_size, "steps": len(order) // batch_size,
                   "order_sha256": core.digest(order.tobytes())}


def exposure(np, order, consumed, base_count, target_count):
    seen = np.zeros(base_count + target_count, dtype=bool)
    selected = order[:consumed]
    seen[selected] = True
    original = int((selected < base_count).sum())
    base_unique, target_unique = int(seen[:base_count].sum()), int(seen[base_count:].sum())
    return {"draws": consumed, "original_draws": original, "target_draws": consumed - original,
            "original_unique": base_unique, "target_unique": target_unique,
            "complete_original_passes": original // base_count,
            "complete_target_passes": (consumed - original) // target_count,
            "eligible": base_unique == base_count and target_unique == target_count}
