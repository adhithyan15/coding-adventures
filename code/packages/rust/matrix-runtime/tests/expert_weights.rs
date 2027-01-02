use matrix_runtime::expert_weights::{ExpertWeightCache, ExpertWeightError, ExpertWeightKey};
use std::{collections::BTreeMap, convert::Infallible};

fn key(expert_id: usize, generation: u64) -> ExpertWeightKey {
    ExpertWeightKey {
        expert_id,
        generation,
    }
}

fn fill(key: ExpertWeightKey, bytes: &mut [u8]) -> Result<usize, Infallible> {
    bytes.fill((key.expert_id as u64 ^ key.generation) as u8);
    Ok(bytes.len())
}

fn unexpected_read(_: ExpertWeightKey, _: &mut [u8]) -> Result<usize, Infallible> {
    panic!("lookup must leave the source untouched")
}

#[test]
fn hits_skip_reads_and_keep_generations_and_models_distinct() {
    let mut left = ExpertWeightCache::new(4);
    let mut right = ExpertWeightCache::new(4);
    let first = key(1, 1);
    let second = key(1, 2);
    assert_eq!(left.get_or_load(first, 2, fill).unwrap(), [0, 0]);
    assert_eq!(left.get_or_load(second, 2, fill).unwrap(), [3, 3]);
    assert_eq!(left.get_or_load(first, 2, unexpected_read).unwrap(), [0, 0]);
    let right_data = right
        .get_or_load(first, 2, |_, bytes| {
            bytes.copy_from_slice(&[5, 6]);
            Ok::<_, Infallible>(2)
        })
        .unwrap();
    assert_eq!(right_data, [5, 6]);
    assert_eq!(left.get_or_load(first, 2, unexpected_read).unwrap(), [0, 0]);
    assert_eq!(left.resident_bytes(), 4);
    assert_eq!(right.resident_bytes(), 2);
}

#[test]
fn invalid_extent_and_impossible_allocation_skip_the_reader() {
    let mut cache = ExpertWeightCache::new(0);
    assert!(matches!(
        cache.get_or_load(key(0, 0), 0, unexpected_read),
        Err(ExpertWeightError::EmptyExtent)
    ));
    assert!(matches!(
        cache.get_or_load(key(0, 0), 1, unexpected_read),
        Err(ExpertWeightError::Oversize {
            requested: 1,
            capacity: 0
        })
    ));
    let mut unrepresentable = ExpertWeightCache::new(usize::MAX);
    unrepresentable.get_or_load(key(1, 0), 2, fill).unwrap();
    assert!(matches!(
        unrepresentable.get_or_load(key(0, 0), usize::MAX, unexpected_read),
        Err(ExpertWeightError::UnrepresentableExtent {
            requested: usize::MAX
        })
    ));
    assert_eq!(unrepresentable.resident_bytes(), 2);
    unrepresentable
        .get_or_load(key(1, 0), 2, unexpected_read)
        .unwrap();
}

#[test]
fn hit_touches_recency_and_mismatched_extent_leaves_it_alone() {
    let mut cache = ExpertWeightCache::new(4);
    let [a, b, c, d] = [key(0, 0), key(1, 0), key(2, 0), key(3, 0)];
    cache.get_or_load(a, 2, fill).unwrap();
    cache.get_or_load(b, 2, fill).unwrap();
    cache.get_or_load(a, 2, unexpected_read).unwrap();
    let wrong = cache.get_or_load(b, 1, unexpected_read);
    assert!(matches!(
        wrong,
        Err(ExpertWeightError::ExtentMismatch {
            cached: 2,
            requested: 1
        })
    ));
    cache.get_or_load(c, 2, fill).unwrap();
    cache.get_or_load(a, 2, unexpected_read).unwrap();
    // A remains after C took the LRU slot. Loading B again invokes the reader.
    let mut read = false;
    let reloaded = cache
        .get_or_load(b, 2, |key, bytes| {
            read = true;
            fill(key, bytes)
        })
        .unwrap();
    assert!(read);
    assert_eq!(reloaded, [1, 1]);
    // This extent forces two evictions.
    cache.get_or_load(d, 3, fill).unwrap();
    assert_eq!(cache.resident_bytes(), 3);
}

#[test]
fn partial_and_failed_reads_never_admit_and_prior_evictions_remain() {
    let mut cache = ExpertWeightCache::new(10);
    let [a, b, c] = [key(1, 0), key(2, 0), key(3, 0)];
    cache.get_or_load(a, 4, fill).unwrap();
    cache.get_or_load(b, 4, fill).unwrap();
    let error = cache.get_or_load(c, 7, |seen, bytes| {
        assert_eq!(seen, c);
        assert_eq!(bytes.len(), 7);
        bytes[0] = 123;
        Err("source failed")
    });
    assert!(matches!(
        error,
        Err(ExpertWeightError::Read("source failed"))
    ));
    assert_eq!(cache.resident_bytes(), 0);
    for reported_count in [0, 6, 8] {
        let error = cache.get_or_load(c, 7, |_, bytes| {
            assert_eq!(bytes, [0; 7]);
            bytes[0] = 1;
            Ok::<_, Infallible>(reported_count)
        });
        assert!(
            matches!(error, Err(ExpertWeightError::CountMismatch { expected: 7, actual })
                         if actual == reported_count)
        );
        assert_eq!(cache.resident_bytes(), 0);
    }
    assert_eq!(cache.get_or_load(c, 7, fill).unwrap(), [3; 7]);
    assert_eq!(cache.resident_bytes(), 7);
}

#[test]
fn cache_matches_bounded_model_across_short_request_sequences() {
    // The model assigns age numbers. The product cache orders its entries
    // without a clock, so this oracle can detect recency bookkeeping errors.
    let actions = [
        (key(0, 1), 2, true),
        (key(0, 2), 2, true),
        (key(1, 1), 3, true),
        (key(0, 1), 3, true),
        (key(2, 1), 4, false),
        (key(2, 2), 6, true),
    ];
    for mut code in 0..actions.len().pow(5) {
        let mut cache = ExpertWeightCache::new(5);
        let mut model = BTreeMap::<(usize, u64), (usize, usize)>::new();
        for age in 0..5 {
            let (key, extent, succeeds) = actions[code % actions.len()];
            code /= actions.len();
            let identity = (key.expert_id, key.generation);
            let mut expected_read = false;
            let expected_ok = if let Some(entry) = model.get_mut(&identity) {
                if entry.0 == extent {
                    entry.1 = age;
                    true
                } else {
                    false
                }
            } else if extent > 5 {
                false
            } else {
                while model.values().map(|(size, _)| size).sum::<usize>() + extent > 5 {
                    let (&evict, _) = model.iter().min_by_key(|(_, (_, last))| last).unwrap();
                    model.remove(&evict);
                }
                expected_read = true;
                if succeeds {
                    model.insert(identity, (extent, age));
                }
                succeeds
            };
            let mut read = false;
            let result = cache.get_or_load(key, extent, |received, bytes| {
                assert_eq!(received, key);
                assert_eq!(bytes.len(), extent);
                assert!(
                    model.values().map(|(size, _)| size).sum::<usize>()
                        + if succeeds { 0 } else { extent }
                        <= 5
                );
                read = true;
                if succeeds {
                    bytes.fill((key.expert_id as u64 ^ key.generation) as u8);
                    Ok(bytes.len())
                } else {
                    Err(())
                }
            });
            assert_eq!(
                expected_read, read,
                "unexpected reader call for {identity:?}"
            );
            assert_eq!(
                expected_ok,
                result.is_ok(),
                "unexpected result for {identity:?}"
            );
            if let Ok(result) = result {
                assert_eq!(
                    result,
                    &vec![(key.expert_id as u64 ^ key.generation) as u8; extent]
                );
            }
            assert_eq!(
                cache.resident_bytes(),
                model.values().map(|(size, _)| size).sum::<usize>()
            );
        }
    }
}

#[test]
fn unwinding_reader_leaves_the_cache_usable() {
    let mut cache = ExpertWeightCache::new(4);
    cache.get_or_load(key(9, 1), 3, fill).unwrap();
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = cache.get_or_load(key(1, 1), 4, |_, bytes| -> Result<usize, Infallible> {
            bytes[0] = 9;
            panic!("cached source panicked");
        });
    }));
    assert!(failed.is_err());
    assert_eq!(cache.resident_bytes(), 0);
    assert_eq!(cache.get_or_load(key(1, 1), 4, fill).unwrap(), [0; 4]);
}

#[test]
fn errors_describe_the_failed_boundary_and_preserve_nested_causes() {
    use std::{error::Error as _, fmt};
    let diagnostics: [ExpertWeightError<fmt::Error>; 5] = [
        ExpertWeightError::EmptyExtent,
        ExpertWeightError::Oversize {
            requested: 2,
            capacity: 1,
        },
        ExpertWeightError::ExtentMismatch {
            cached: 1,
            requested: 2,
        },
        ExpertWeightError::CountMismatch {
            expected: 2,
            actual: 1,
        },
        ExpertWeightError::UnrepresentableExtent {
            requested: usize::MAX,
        },
    ];
    for error in diagnostics {
        assert!(!error.to_string().is_empty());
        assert!(error.source().is_none());
    }
    let impossible = Vec::<u8>::new().try_reserve_exact(usize::MAX).unwrap_err();
    let allocate = ExpertWeightError::<fmt::Error>::Allocation(impossible);
    assert!(allocate.to_string().contains("reserve"));
    assert!(allocate.source().is_some());
    let mut cache = ExpertWeightCache::new(1);
    let read = cache
        .get_or_load(key(1, 0), 1, |_, _| Err(fmt::Error))
        .unwrap_err();
    assert!(read.to_string().contains("read"));
    assert!(read.source().is_some());
}
