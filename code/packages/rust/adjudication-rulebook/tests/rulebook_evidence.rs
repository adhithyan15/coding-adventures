//! ADJ14 warrant evidence for `acquire_rulebook`.
//!
//! Each test here is a *warrant twin*: it drives the real
//! [`adjudication_rulebook::acquire_rulebook`] orchestrator end-to-end
//! through a scripted gateway and pins one row of the slice-5 claim
//! table (`code/specs/ADJ14-rulebook-acquisition-warrant-rows.md`).
//! The rows are markdown bound to these twins, not `.warrant`
//! op-table claims (see gap G1 in that file). The suite asserts the
//! properties the warrant rows claim:
//!
//! * every `AcquireRulebookError` variant is reachable and its
//!   `Display` names the failing primitive;
//! * the happy path records both call records, both prompt versions,
//!   the elicit-side provider identity, and `as_of` passthrough;
//! * the decompose call is namespaced (`DOMAIN: <domain>/rulebook`)
//!   so audit consumers can tell rulebook decompositions apart;
//! * decoder caps fail closed end-to-end (shape mismatch →
//!   `validation_passed == false`, never a panic, never `Ok(true)`);
//! * both primitives pin `max_tokens == 8192` (decoder-cap pin).
//!
//! The scripted client mirrors the crate's own `ScriptedDual` test
//! helper (same response shapes) but additionally *captures* every
//! request it sees, so the tests can assert on prompts and caps. The
//! fixtures reuse the crate's documented valid-IR recipe (facts
//! tiling the source text plus a synthesized `Query`).

use adjudication_rulebook::{
    acquire_rulebook, AcquireRulebookError, AcquireRulebookRequest, RulebookTrust,
};
use llm_gateway::{
    Capabilities, CompletionJsonResponse, CompletionRequest, CompletionResponse, FinishReason,
    JsonSchema, LlmClient, LlmError, MessageContent, ProviderIdentity, TokenUsage,
};
use llm_primitives::{
    GatewayConfig, PrimitiveError, Role, DECOMPOSE_TEXT_PROMPT_VERSION, ELICIT_RULES_PROMPT_VERSION,
};
use std::sync::Mutex;

fn evidence_identity() -> ProviderIdentity {
    ProviderIdentity {
        vendor: "warrant-mock".into(),
        model_family: "evidence-scribe".into(),
        model_version: "s5".into(),
        endpoint: None,
    }
}

/// A DIFFERENT identity for the decompose-side client: the R1 twin
/// pins that `model_identity` is the elicit-side provider, which is
/// only meaningful when the two sides are distinguishable (secrev
/// finding 3).
fn decompose_identity() -> ProviderIdentity {
    ProviderIdentity {
        vendor: "warrant-mock".into(),
        model_family: "evidence-scribe-decompose".into(),
        model_version: "s5".into(),
        endpoint: None,
    }
}

/// One captured LLM call: enough of the request to pin the warrant's
/// prompt-shape and decoder-cap claims.
#[derive(Debug, Clone)]
struct CapturedCall {
    /// Which client method served it (`"complete"` or `"complete_json"`).
    method: &'static str,
    max_tokens: Option<usize>,
    /// Full user-message text (small in these fixtures).
    user_text: String,
}

/// Scripted client with request capture. Scripted outcomes are
/// *repeatable* (cloned per call, not consumed): the truncation-retry
/// wrapper may re-issue a failing call, and the test must see the same
/// deterministic outcome rather than a mock-exhaustion panic.
struct EvidenceClient {
    identity: ProviderIdentity,
    text_outcome: Result<String, LlmError>,
    json_outcome: Result<serde_json::Value, LlmError>,
    /// Shared log: `GatewayConfig::with_client` takes ownership of the
    /// client, so tests grab a handle *before* moving it in.
    captured: std::sync::Arc<Mutex<Vec<CapturedCall>>>,
}

impl EvidenceClient {
    fn new(text: Result<String, LlmError>, json: Result<serde_json::Value, LlmError>) -> Self {
        Self {
            identity: evidence_identity(),
            text_outcome: text,
            json_outcome: json,
            captured: std::sync::Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn with_identity(mut self, identity: ProviderIdentity) -> Self {
        self.identity = identity;
        self
    }

    fn log_handle(&self) -> std::sync::Arc<Mutex<Vec<CapturedCall>>> {
        self.captured.clone()
    }

    #[allow(dead_code)]
    fn calls(&self) -> Vec<CapturedCall> {
        self.captured.lock().unwrap().clone()
    }

    fn capture(&self, method: &'static str, req: &CompletionRequest) {
        let user_text = req
            .messages
            .iter()
            .filter_map(|m| match &m.content {
                MessageContent::Text(t) => Some(t.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        self.captured.lock().unwrap().push(CapturedCall {
            method,
            max_tokens: req.max_tokens,
            user_text,
        });
    }
}

impl LlmClient for EvidenceClient {
    fn identity(&self) -> ProviderIdentity {
        self.identity.clone()
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::modern_frontier()
    }

    fn complete(&self, req: CompletionRequest) -> Result<CompletionResponse, LlmError> {
        self.capture("complete", &req);
        match &self.text_outcome {
            Ok(text) => Ok(CompletionResponse {
                text: text.clone(),
                model: self.identity.model_family.clone(),
                usage: TokenUsage {
                    input_tokens: 200,
                    output_tokens: 300,
                    cached_tokens: 0,
                },
                finish_reason: FinishReason::Stop,
                provider_id: self.identity.clone(),
                latency_ms: 900,
            }),
            Err(e) => Err(clone_llm_error(e)),
        }
    }

    fn complete_json(
        &self,
        req: CompletionRequest,
        _schema: &JsonSchema,
    ) -> Result<CompletionJsonResponse, LlmError> {
        self.capture("complete_json", &req);
        match &self.json_outcome {
            Ok(json) => Ok(CompletionJsonResponse {
                raw_text: serde_json::to_string(json).unwrap_or_default(),
                parsed: json.clone(),
                schema_valid: true,
                model: self.identity.model_family.clone(),
                usage: TokenUsage {
                    input_tokens: 400,
                    output_tokens: 250,
                    cached_tokens: 0,
                },
                provider_id: self.identity.clone(),
                latency_ms: 1500,
                polyfill_used: false,
            }),
            Err(e) => Err(clone_llm_error(e)),
        }
    }
}

fn clone_llm_error(e: &LlmError) -> LlmError {
    match e {
        LlmError::Transport { provider, detail } => LlmError::Transport {
            provider: provider.clone(),
            detail: detail.clone(),
        },
        other => panic!("evidence fixtures only script Transport errors, got: {other:?}"),
    }
}

fn transport_error() -> LlmError {
    LlmError::Transport {
        provider: evidence_identity(),
        detail: "warrant fixture: scripted outage".into(),
    }
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn sample_rule_text() -> String {
    "COVERAGE: TSA carry-on rules as of ~2024.\n\
     1. Passengers may carry one carry-on bag.\n\
     2. Strike-anywhere matches are prohibited.\n"
        .to_string()
}

fn sample_request() -> AcquireRulebookRequest {
    AcquireRulebookRequest {
        document_id: "rulebook-tsa-2026-05-12".into(),
        domain: "tsa-declaration".into(),
        scope: Some("carry-on baggage".into()),
        as_of: "2026-05-12".into(),
        language_hint: None,
    }
}

/// Valid IR: two facts tiling the rule text plus a synthesized Query
/// (the crate's documented valid recipe).
fn valid_ir() -> serde_json::Value {
    let text_len = sample_rule_text().len();
    serde_json::json!({
        "document_id": "rulebook-tsa-2026-05-12",
        "nodes": [
            {
                "id": "N1",
                "kind": "Fact",
                "term": { "functor": "carry_on", "args": [{"atom": "one"}] },
                "source_spans": [{ "start": 0, "end": text_len / 2 }]
            },
            {
                "id": "N2",
                "kind": "Fact",
                "term": { "functor": "prohibited", "args": [{"atom": "strike_anywhere_matches"}] },
                "source_spans": [{ "start": text_len / 2, "end": text_len }]
            },
            {
                "id": "Q1",
                "kind": "Query",
                "term": { "functor": "compliant", "args": [{"atom": "passenger"}] },
                "source_spans": []
            }
        ],
        "edges": []
    })
}

/// Gateway with the rule-extractor role serving `text` and the
/// extractor role serving `json`. For twins that need request
/// capture, build the `EvidenceClient`s directly and grab their log
/// handles before moving them into a `GatewayConfig` (see the
/// namespacing twin).
fn gateway_with(
    text: Result<String, LlmError>,
    json: Result<serde_json::Value, LlmError>,
) -> GatewayConfig {
    GatewayConfig::new()
        .with_client(
            Role::RuleExtractor,
            Box::new(EvidenceClient::new(text, Err(transport_error()))),
        )
        .with_client(
            Role::Extractor,
            Box::new(EvidenceClient::new(Err(transport_error()), json)),
        )
}

// ---------------------------------------------------------------------------
// Twins
// ---------------------------------------------------------------------------

/// Happy-path row: full audit trail, prompt versions, identity, `as_of`.
/// Builds its own gateway (rather than `gateway_with`) so the two
/// sides carry distinct identities and the elicit-side pin is real.
#[test]
fn twin_happy_path_records_full_audit_trail() {
    let elicit = EvidenceClient::new(Ok(sample_rule_text()), Err(transport_error()));
    let extractor = EvidenceClient::new(Err(transport_error()), Ok(valid_ir()))
        .with_identity(decompose_identity());
    let g = GatewayConfig::new()
        .with_client(Role::RuleExtractor, Box::new(elicit))
        .with_client(Role::Extractor, Box::new(extractor));
    let rb = acquire_rulebook(&sample_request(), &g).expect("acquire should succeed");

    assert_eq!(rb.trust, RulebookTrust::Tentative);
    assert_eq!(rb.document_id, "rulebook-tsa-2026-05-12");
    assert_eq!(rb.domain, "tsa-declaration");
    assert_eq!(rb.scope.as_deref(), Some("carry-on baggage"));
    assert_eq!(rb.as_of, "2026-05-12");
    assert!(rb.source_text.contains("COVERAGE:"));
    assert!(
        rb.validation_passed,
        "IR should validate: {:?}",
        rb.validation_error
    );
    assert_eq!(rb.validation_error, None);
    assert_eq!(rb.model_identity, evidence_identity());
    assert_eq!(rb.elicit_prompt_version, ELICIT_RULES_PROMPT_VERSION);
    assert_eq!(rb.decompose_prompt_version, DECOMPOSE_TEXT_PROMPT_VERSION);
    assert_eq!(rb.audit_trail.len(), 2);
    assert_eq!(rb.audit_trail[0].primitive, "elicit_rules");
    assert_eq!(rb.audit_trail[1].primitive, "decompose_text");
    assert_eq!(rb.audit_trail[0].provider, evidence_identity());
    assert_eq!(rb.audit_trail[1].provider, decompose_identity());
}

/// Namespacing row: the decompose call carries
/// `DOMAIN: <domain>/rulebook`, distinguishing rulebook
/// decompositions from facts decompositions in the audit trail.
#[test]
fn twin_decompose_call_is_namespaced_to_rulebook() {
    let elicit = EvidenceClient::new(Ok(sample_rule_text()), Err(transport_error()));
    let extractor = EvidenceClient::new(Err(transport_error()), Ok(valid_ir()));
    let extractor_log = extractor.log_handle();
    let g = GatewayConfig::new()
        .with_client(Role::RuleExtractor, Box::new(elicit))
        .with_client(Role::Extractor, Box::new(extractor));

    acquire_rulebook(&sample_request(), &g).expect("acquire should succeed");

    let calls = extractor_log.lock().unwrap();
    let decompose_calls: Vec<&CapturedCall> = calls
        .iter()
        .filter(|c| c.method == "complete_json")
        .collect();
    assert_eq!(
        decompose_calls.len(),
        1,
        "one decompose call, got: {calls:?}"
    );
    assert!(
        decompose_calls[0]
            .user_text
            .contains("DOMAIN: tsa-declaration/rulebook"),
        "decompose prompt must carry the namespaced domain, got:\n{}",
        decompose_calls[0].user_text
    );
}

/// Decoder-cap row: both primitives pin `max_tokens == 8192`.
#[test]
fn twin_decoder_caps_pinned_end_to_end() {
    let elicit = EvidenceClient::new(Ok(sample_rule_text()), Err(transport_error()));
    let extractor = EvidenceClient::new(Err(transport_error()), Ok(valid_ir()));
    let elicit_log = elicit.log_handle();
    let extractor_log = extractor.log_handle();
    let g = GatewayConfig::new()
        .with_client(Role::RuleExtractor, Box::new(elicit))
        .with_client(Role::Extractor, Box::new(extractor));

    acquire_rulebook(&sample_request(), &g).expect("acquire should succeed");

    for (name, log) in [("elicit", &elicit_log), ("decompose", &extractor_log)] {
        let calls = log.lock().unwrap();
        assert_eq!(
            calls.len(),
            1,
            "{name} should fire exactly once, got: {calls:?}"
        );
        assert_eq!(
            calls[0].max_tokens,
            Some(8192),
            "{name} must pin max_tokens == 8192"
        );
    }
}

/// Failure twin 1: elicit transport failure → `ElicitFailed`, and the
/// `Display` names the failing primitive.
#[test]
fn twin_elicit_failure_names_primitive() {
    let g = gateway_with(Err(transport_error()), Ok(valid_ir()));
    let err = acquire_rulebook(&sample_request(), &g).unwrap_err();
    assert!(
        matches!(err, AcquireRulebookError::ElicitFailed(_)),
        "expected ElicitFailed, got: {err:?}"
    );
    assert!(
        err.to_string().contains("elicit_rules failed"),
        "Display must name the primitive, got: {err}"
    );
}

/// Failure twin 2: decompose transport failure → `DecomposeFailed`,
/// `Display` names the primitive.
#[test]
fn twin_decompose_failure_names_primitive() {
    let g = gateway_with(Ok(sample_rule_text()), Err(transport_error()));
    let err = acquire_rulebook(&sample_request(), &g).unwrap_err();
    assert!(
        matches!(err, AcquireRulebookError::DecomposeFailed(_)),
        "expected DecomposeFailed, got: {err:?}"
    );
    assert!(
        err.to_string().contains("decompose_text failed"),
        "Display must name the primitive, got: {err}"
    );
}

/// Failure twin 3: non-object JSON from the model →
/// `ValidationExhausted` inside `DecomposeFailed` (never a panic,
/// never a silently empty rulebook).
#[test]
fn twin_non_object_json_is_decompose_failed() {
    let g = gateway_with(Ok(sample_rule_text()), Ok(serde_json::json!([1, 2, 3])));
    let err = acquire_rulebook(&sample_request(), &g).unwrap_err();
    // Pin the INNER variant too (secrev finding 4): a future change
    // of the wrapped error must break this twin, not slip past it.
    assert!(
        matches!(
            err,
            AcquireRulebookError::DecomposeFailed(PrimitiveError::ValidationExhausted { .. })
        ),
        "expected DecomposeFailed(ValidationExhausted), got: {err:?}"
    );
}

/// Decoder row 1: JSON that is an object but misses the v3 IR shape
/// (no `nodes` array) → rulebook returned with
/// `validation_passed == false` and the shape diagnostic.
#[test]
fn twin_ir_shape_mismatch_fails_closed() {
    let shapeless = serde_json::json!({
        "document_id": "rulebook-tsa-2026-05-12",
        "paragraphs": ["the model ignored the schema"]
    });
    let g = gateway_with(Ok(sample_rule_text()), Ok(shapeless));
    let rb = acquire_rulebook(&sample_request(), &g).expect("shape mismatch is not fatal");
    assert!(!rb.validation_passed);
    let diagnostic = rb.validation_error.expect("diagnostic must be recorded");
    assert!(
        diagnostic.contains("did not match the v3 IR shape"),
        "unexpected diagnostic: {diagnostic}"
    );
}

/// Decoder row 2: duplicate node ids decode fine but fail
/// `adjudication_ir::validate` → `validation_passed == false` with
/// the validator's error recorded (first error's `Debug`).
#[test]
fn twin_duplicate_node_ids_fail_validation() {
    let text_len = sample_rule_text().len();
    let dupes = serde_json::json!({
        "document_id": "rulebook-tsa-2026-05-12",
        "nodes": [
            {
                "id": "N1",
                "kind": "Fact",
                "term": { "functor": "carry_on", "args": [{"atom": "one"}] },
                "source_spans": [{ "start": 0, "end": text_len }]
            },
            {
                "id": "N1",
                "kind": "Fact",
                "term": { "functor": "prohibited", "args": [{"atom": "x"}] },
                "source_spans": [{ "start": 0, "end": text_len }]
            }
        ],
        "edges": []
    });
    let g = gateway_with(Ok(sample_rule_text()), Ok(dupes));
    let rb = acquire_rulebook(&sample_request(), &g).expect("validate failure is not fatal");
    assert!(!rb.validation_passed);
    let diagnostic = rb.validation_error.expect("diagnostic must be recorded");
    assert!(
        diagnostic.contains("uplicate"),
        "unexpected diagnostic: {diagnostic}"
    );
}

/// Decoder row 3: a term nested past `MAX_TERM_DEPTH` is
/// TRUNCATED by the decoder (fail closed, not fatal): the over-deep
/// argument is dropped but every ancestor survives, so the node is
/// KEPT with a mutated term — `validate()` checks the truncated
/// term, not an empty IR (secrev finding 1; the exact truncation
/// shape is pinned by the `decoder_truncates_over_deep_term_arg_only`
/// unit test). The row pins that the over-deep term neither panics
/// nor poisons the document.
#[test]
fn twin_over_deep_term_is_truncated_not_fatal() {
    fn nested(depth: usize) -> serde_json::Value {
        let mut term = serde_json::json!({"atom": "leaf"});
        for _ in 0..depth {
            term = serde_json::json!({"functor": "f", "args": [term]});
        }
        term
    }
    let deep = serde_json::json!({
        "document_id": "rulebook-tsa-2026-05-12",
        "nodes": [
            {
                "id": "N-deep",
                "kind": "Entity",
                "term": nested(100),
                "source_spans": []
            }
        ],
        "edges": []
    });
    let g = gateway_with(Ok(sample_rule_text()), Ok(deep));
    let rb = acquire_rulebook(&sample_request(), &g).expect("over-deep term is not fatal");
    // The node SURVIVES with a truncated term (depth capped at
    // MAX_TERM_DEPTH + 1 — see the unit pin); the truncated IR
    // validates. (The raw JSON is preserved untouched in
    // `ir_document` for inspection.)
    assert!(rb.validation_passed);
    assert_eq!(
        rb.ir_document
            .get("nodes")
            .and_then(|n| n.as_array())
            .map(|a| a.len()),
        Some(1),
        "raw JSON must be preserved verbatim"
    );
}
