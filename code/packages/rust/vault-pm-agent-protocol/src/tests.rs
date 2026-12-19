use super::*;

#[test]
fn debug_formatting_covers_every_variant_and_redacts_secrets() {
    assert_eq!(format!("{:?}", AgentRequest::Ping), "AgentRequest::Ping");
    assert_eq!(
        format!(
            "{:?}",
            AgentRequest::GetPassphrase {
                vault_name: "personal".to_owned()
            }
        ),
        "AgentRequest::GetPassphrase { vault_name: \"personal\" }"
    );
    assert_eq!(
        format!(
            "{:?}",
            AgentRequest::Lock {
                vault_name: Some("personal".to_owned())
            }
        ),
        "AgentRequest::Lock { vault_name: Some(\"personal\") }"
    );
    assert_eq!(
        format!("{:?}", AgentRequest::Status),
        "AgentRequest::Status"
    );
    assert_eq!(
        format!("{:?}", AgentRequest::Shutdown),
        "AgentRequest::Shutdown"
    );

    assert_eq!(format!("{:?}", AgentResponse::Ok), "AgentResponse::Ok");
    assert_eq!(
        format!(
            "{:?}",
            AgentResponse::Passphrase(Zeroizing::new(b"secret".to_vec()))
        ),
        "AgentResponse::Passphrase(<redacted>)"
    );
    assert_eq!(
        format!("{:?}", AgentResponse::NotRetained),
        "AgentResponse::NotRetained"
    );
    assert_eq!(
        format!(
            "{:?}",
            AgentResponse::Status(vec![VaultStatusEntry {
                vault_name: "personal".to_owned(),
                remaining_ms: 5_000,
            }])
        ),
        "AgentResponse::Status([VaultStatusEntry { vault_name: \"personal\", remaining_ms: 5000 }])"
    );
    assert_eq!(
        format!("{:?}", AgentResponse::Err(AgentErrorCode::Internal)),
        "AgentResponse::Err(Internal)"
    );
}

#[test]
fn ping_round_trips() {
    let encoded = AgentRequest::Ping.encode().unwrap();
    assert!(matches!(
        AgentRequest::decode(&encoded).unwrap(),
        AgentRequest::Ping
    ));
}

#[test]
fn unlock_round_trips_and_redacts_debug() {
    let request = AgentRequest::Unlock {
        vault_name: "personal".to_owned(),
        passphrase: Zeroizing::new(b"correct horse battery staple".to_vec()),
        idle_bound_ms: 300_000,
    };
    assert_eq!(
        format!("{request:?}"),
        "AgentRequest::Unlock { vault_name: \"personal\", passphrase: \"<redacted>\", .. }"
    );
    let encoded = request.encode().unwrap();
    match AgentRequest::decode(&encoded).unwrap() {
        AgentRequest::Unlock {
            vault_name,
            passphrase,
            idle_bound_ms,
        } => {
            assert_eq!(vault_name, "personal");
            assert_eq!(&*passphrase, b"correct horse battery staple");
            assert_eq!(idle_bound_ms, 300_000);
        }
        other => panic!("wrong variant: {other:?}"),
    }
}

#[test]
fn get_passphrase_round_trips() {
    let encoded = AgentRequest::GetPassphrase {
        vault_name: "work".to_owned(),
    }
    .encode()
    .unwrap();
    match AgentRequest::decode(&encoded).unwrap() {
        AgentRequest::GetPassphrase { vault_name } => assert_eq!(vault_name, "work"),
        other => panic!("wrong variant: {other:?}"),
    }
}

#[test]
fn lock_round_trips_both_forms() {
    for name in [None, Some("personal".to_owned())] {
        let encoded = AgentRequest::Lock {
            vault_name: name.clone(),
        }
        .encode()
        .unwrap();
        match AgentRequest::decode(&encoded).unwrap() {
            AgentRequest::Lock { vault_name } => assert_eq!(vault_name, name),
            other => panic!("wrong variant: {other:?}"),
        }
    }
}

#[test]
fn status_and_shutdown_round_trip() {
    assert!(matches!(
        AgentRequest::decode(&AgentRequest::Status.encode().unwrap()).unwrap(),
        AgentRequest::Status
    ));
    assert!(matches!(
        AgentRequest::decode(&AgentRequest::Shutdown.encode().unwrap()).unwrap(),
        AgentRequest::Shutdown
    ));
}

#[test]
fn responses_round_trip() {
    assert!(matches!(
        AgentResponse::decode(&AgentResponse::Ok.encode().unwrap()).unwrap(),
        AgentResponse::Ok
    ));
    assert!(matches!(
        AgentResponse::decode(&AgentResponse::NotRetained.encode().unwrap()).unwrap(),
        AgentResponse::NotRetained
    ));
    let passphrase = AgentResponse::Passphrase(Zeroizing::new(b"a passphrase value".to_vec()));
    match AgentResponse::decode(&passphrase.encode().unwrap()).unwrap() {
        AgentResponse::Passphrase(value) => assert_eq!(&*value, b"a passphrase value"),
        other => panic!("wrong variant: {other:?}"),
    }
    let status = AgentResponse::Status(vec![
        VaultStatusEntry {
            vault_name: "personal".to_owned(),
            remaining_ms: 12_000,
        },
        VaultStatusEntry {
            vault_name: "work".to_owned(),
            remaining_ms: 0,
        },
    ]);
    match AgentResponse::decode(&status.encode().unwrap()).unwrap() {
        AgentResponse::Status(entries) => {
            assert_eq!(entries.len(), 2);
            assert_eq!(entries[0].vault_name, "personal");
            assert_eq!(entries[0].remaining_ms, 12_000);
            assert_eq!(entries[1].vault_name, "work");
            assert_eq!(entries[1].remaining_ms, 0);
        }
        other => panic!("wrong variant: {other:?}"),
    }
    for code in [
        AgentErrorCode::Malformed,
        AgentErrorCode::NotRetained,
        AgentErrorCode::Internal,
        AgentErrorCode::CapacityExceeded,
    ] {
        let response = AgentResponse::Err(code);
        match AgentResponse::decode(&response.encode().unwrap()).unwrap() {
            AgentResponse::Err(decoded) => assert_eq!(decoded, code),
            other => panic!("wrong variant: {other:?}"),
        }
    }
}

#[test]
fn malformed_bytes_are_refused_not_guessed_at() {
    assert_eq!(AgentRequest::decode(&[]).unwrap_err(), ProtocolError);
    assert_eq!(
        AgentRequest::decode(&[PROTOCOL_VERSION + 1, TAG_PING]).unwrap_err(),
        ProtocolError
    );
    assert_eq!(
        AgentRequest::decode(&[PROTOCOL_VERSION, 0xEE]).unwrap_err(),
        ProtocolError
    );
    // Trailing garbage after a complete Ping is refused, not ignored.
    assert_eq!(
        AgentRequest::decode(&[PROTOCOL_VERSION, TAG_PING, 0]).unwrap_err(),
        ProtocolError
    );
    // A truncated Unlock (name present, passphrase length missing).
    let mut truncated = vec![PROTOCOL_VERSION, TAG_UNLOCK, 4];
    truncated.extend_from_slice(b"work");
    assert_eq!(AgentRequest::decode(&truncated).unwrap_err(), ProtocolError);
    assert_eq!(
        AgentResponse::decode(&[PROTOCOL_VERSION, TAG_ERROR, 0xEE]).unwrap_err(),
        ProtocolError
    );
}

/// A hand-crafted frame — never produced by [`AgentRequest::encode`] —
/// naming a vault outside the allowed character set is refused at
/// decode time.
///
/// This is the attack this test exists to close: the socket's peer check
/// (`vault-pm-agent-host::peer`) authenticates only "the same local
/// user," never "the genuine `vault-pm` binary," so any same-user
/// process can write raw bytes to the socket. Without this check, a
/// crafted `Unlock` naming a vault such as `personal","evil":true` (or
/// containing a raw terminal escape sequence) would be retained
/// verbatim and later rendered, unescaped, into `agent status`'s
/// plain-text and `--json` output.
#[test]
fn a_vault_name_outside_the_allowed_character_set_is_refused_at_decode_time() {
    for hostile in [
        "personal\",\"evil\":true".as_bytes(),
        b"personal\"".as_slice(),
        b"personal\\",
        b"personal\n",
        b"personal\x1b[31m",
        b" personal",
        b"-leading-dash",
        b"_leading-underscore",
    ] {
        let mut frame = vec![PROTOCOL_VERSION, TAG_GET_PASSPHRASE];
        #[allow(clippy::cast_possible_truncation)]
        frame.push(hostile.len() as u8);
        frame.extend_from_slice(hostile);
        assert!(
            matches!(AgentRequest::decode(&frame), Err(ProtocolError)),
            "{hostile:?} must be refused"
        );
    }
    // The one legitimate case adjacent to the refused ones above: a
    // non-leading `-`/`_` is fine, matching `ConfigName`'s own rule.
    let mut legitimate = vec![PROTOCOL_VERSION, TAG_GET_PASSPHRASE, 12];
    legitimate.extend_from_slice(b"work-laptop_");
    assert!(AgentRequest::decode(&legitimate).is_ok());
}

#[test]
fn oversized_fields_are_refused_at_encode_time() {
    let long_name = "a".repeat(MAX_VAULT_NAME_BYTES + 1);
    assert!(matches!(
        AgentRequest::GetPassphrase {
            vault_name: long_name
        }
        .encode(),
        Err(ProtocolError)
    ));
    let long_passphrase = vec![b'x'; MAX_PASSPHRASE_BYTES + 1];
    assert!(matches!(
        AgentRequest::Unlock {
            vault_name: "personal".to_owned(),
            passphrase: Zeroizing::new(long_passphrase),
            idle_bound_ms: 1_000,
        }
        .encode(),
        Err(ProtocolError)
    ));
    let empty_name = String::new();
    assert!(matches!(
        AgentRequest::GetPassphrase {
            vault_name: empty_name
        }
        .encode(),
        Err(ProtocolError)
    ));
}

#[test]
fn oversized_status_report_is_refused_at_encode_time() {
    let entries: Vec<_> = (0..=MAX_STATUS_VAULTS)
        .map(|index| VaultStatusEntry {
            vault_name: format!("v{index}"),
            remaining_ms: 0,
        })
        .collect();
    assert!(matches!(
        AgentResponse::Status(entries).encode(),
        Err(ProtocolError)
    ));
}

#[test]
fn maximum_size_frames_encode_and_round_trip() {
    let request = AgentRequest::Unlock {
        vault_name: "a".repeat(MAX_VAULT_NAME_BYTES),
        passphrase: Zeroizing::new(vec![b'p'; MAX_PASSPHRASE_BYTES]),
        idle_bound_ms: u64::MAX,
    };
    let encoded = request.encode().unwrap();
    assert!(encoded.len() <= MAX_FRAME_BYTES);
    assert!(AgentRequest::decode(&encoded).is_ok());
}

/// `encode` never reallocates while a secret is already resident in the
/// buffer, across a sweep of realistic passphrase and vault-name
/// lengths.
///
/// This is the direct, empirical form of the security-review finding
/// this test closes: a buffer that starts at length 1 and grows via
/// `push`/`extend_from_slice` reallocates for the overwhelming majority
/// of real passphrase lengths, and `Zeroizing` only wipes the
/// allocation it *currently* holds at drop — never an allocation the
/// buffer already grew out of and the global allocator already freed
/// unscrubbed. `Vec::capacity()` staying exactly equal to the reserved
/// upfront capacity, for every length in this sweep, is what proves no
/// such reallocation happened.
#[test]
fn encode_never_reallocates_a_buffer_already_holding_a_secret() {
    for vault_name_len in [1_usize, 8, 32, MAX_VAULT_NAME_BYTES] {
        for passphrase_len in 0..=200_usize {
            let request = AgentRequest::Unlock {
                vault_name: "a".repeat(vault_name_len),
                passphrase: Zeroizing::new(vec![b'p'; passphrase_len]),
                idle_bound_ms: 300_000,
            };
            let capacity_before = request.encoded_capacity();
            let encoded = request.encode().unwrap();
            assert_eq!(
                encoded.len(),
                capacity_before,
                "vault_name_len={vault_name_len} passphrase_len={passphrase_len}"
            );
            assert_eq!(
                encoded.capacity(),
                capacity_before,
                "encode reallocated for vault_name_len={vault_name_len} \
                 passphrase_len={passphrase_len}: a secret-bearing buffer left \
                 unscrubbed plaintext behind"
            );
        }
    }

    // Same property for the response side's `Passphrase` arm.
    for passphrase_len in 0..=200_usize {
        let response = AgentResponse::Passphrase(Zeroizing::new(vec![b'p'; passphrase_len]));
        let capacity_before = response.encoded_capacity();
        let encoded = response.encode().unwrap();
        assert_eq!(
            encoded.len(),
            capacity_before,
            "passphrase_len={passphrase_len}"
        );
        assert_eq!(
            encoded.capacity(),
            capacity_before,
            "encode reallocated for passphrase_len={passphrase_len}"
        );
    }
}
