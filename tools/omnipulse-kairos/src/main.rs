use serde::{Deserialize, Serialize};
use std::env;
use std::io::{self, Read};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PulseState {
    Ico,
    Dodeca,
    Rhombic,
    Sanctuary,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EventKind {
    CodeEvidence,
    SemanticExploration,
    StateTransition,
    Recovery,
    NoEvent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StateEvidence {
    evidence_ref: String,
    supports: PulseState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct RouteCandidate {
    id: String,
    state: PulseState,
    score: f64,
    legal: bool,
    #[serde(default)]
    evidence_refs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct RouteRequest {
    current_state: PulseState,
    #[serde(default)]
    event: Option<EventKind>,
    #[serde(default)]
    evidence: Vec<StateEvidence>,
    #[serde(default)]
    candidates: Vec<RouteCandidate>,
    #[serde(default)]
    payload: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Route,
    Retain,
    Unknown,
    Block,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct PulseStatePolicy {
    state: PulseState,
    tempo: &'static str,
    required_tools: &'static [&'static str],
    evidence_required: bool,
    write_allowed: bool,
    law: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct RouteResult {
    schema: &'static str,
    engine: &'static str,
    semantic_governor: &'static str,
    operator: &'static str,
    decision: Decision,
    state: PulseState,
    policy: PulseStatePolicy,
    selected_candidate: Option<String>,
    rejected_before_argmax: Vec<String>,
    protected_alternatives: Vec<PulseState>,
    blockers: Vec<String>,
    chain: [&'static str; 8],
}

const CHAIN: [&str; 8] = [
    "SigmaGateFirst",
    "Distinction",
    "LiminalKairos",
    "typed_event_evidence",
    "PulseStatePolicy",
    "AdaptiveValveSigma_Argmax_ID",
    "KairosFaber",
    "ProteinReturn",
];

fn event_state(event: EventKind) -> Option<PulseState> {
    match event {
        EventKind::CodeEvidence => Some(PulseState::Ico),
        EventKind::SemanticExploration => Some(PulseState::Dodeca),
        EventKind::StateTransition => Some(PulseState::Rhombic),
        EventKind::Recovery => Some(PulseState::Sanctuary),
        EventKind::NoEvent => None,
    }
}

fn policy(state: PulseState) -> PulseStatePolicy {
    match state {
        PulseState::Ico => PulseStatePolicy {
            state,
            tempo: "strict",
            required_tools: &["tests", "diff"],
            evidence_required: true,
            write_allowed: false,
            law: "No evidence -> no claim.",
        },
        PulseState::Dodeca => PulseStatePolicy {
            state,
            tempo: "exploratory",
            required_tools: &[],
            evidence_required: true,
            write_allowed: false,
            law: "No preservation -> no transcendence.",
        },
        PulseState::Rhombic => PulseStatePolicy {
            state,
            tempo: "transitional",
            required_tools: &["omnipulse-envie"],
            evidence_required: true,
            write_allowed: true,
            law: "No preflight -> no movement.",
        },
        PulseState::Sanctuary => PulseStatePolicy {
            state,
            tempo: "silent_reset",
            required_tools: &[],
            evidence_required: false,
            write_allowed: false,
            law: "No silence -> no clean pulse.",
        },
        PulseState::Unknown => PulseStatePolicy {
            state,
            tempo: "hold",
            required_tools: &[],
            evidence_required: true,
            write_allowed: false,
            law: "Insufficient distinction -> UNKNOWN.",
        },
    }
}

fn distinct_evidence_states(evidence: &[StateEvidence]) -> Vec<PulseState> {
    let mut states = Vec::new();
    for item in evidence {
        if !states.contains(&item.supports) {
            states.push(item.supports);
        }
    }
    states
}

fn argmax_id(candidates: &[RouteCandidate]) -> Option<&RouteCandidate> {
    candidates.iter().max_by(|left, right| {
        left.score
            .partial_cmp(&right.score)
            .unwrap_or(std::cmp::Ordering::Less)
            .then_with(|| right.id.cmp(&left.id))
    })
}

fn route(request: &RouteRequest) -> RouteResult {
    let mut blockers = Vec::new();
    let mut rejected_before_argmax = Vec::new();
    let request_evidence_refs = request
        .evidence
        .iter()
        .map(|evidence| evidence.evidence_ref.as_str())
        .collect::<Vec<_>>();
    let legal_candidates = request
        .candidates
        .iter()
        .filter(|candidate| {
            let legal = candidate.legal
                && candidate.state != PulseState::Unknown
                && !candidate.evidence_refs.is_empty()
                && candidate
                    .evidence_refs
                    .iter()
                    .all(|reference| request_evidence_refs.contains(&reference.as_str()))
                && request
                    .evidence
                    .iter()
                    .any(|evidence| evidence.supports == candidate.state);
            if !legal {
                rejected_before_argmax.push(candidate.id.clone());
            }
            legal
        })
        .cloned()
        .collect::<Vec<_>>();

    if request.event == Some(EventKind::NoEvent) {
        return RouteResult {
            schema: "omnipulse_kairos_typed_route_v1",
            engine: "PulseStatePolicy",
            semantic_governor: "OmniPulse",
            operator: "AVAEON Codex",
            decision: Decision::Retain,
            state: request.current_state,
            policy: policy(request.current_state),
            selected_candidate: None,
            rejected_before_argmax,
            protected_alternatives: Vec::new(),
            blockers,
            chain: CHAIN,
        };
    }

    let Some(event) = request.event else {
        blockers.push("missing_typed_event".to_string());
        return unknown_result(
            rejected_before_argmax,
            Vec::new(),
            blockers,
            Decision::Unknown,
        );
    };
    let expected_state = event_state(event).expect("NoEvent returned above");
    let evidence_states = distinct_evidence_states(&request.evidence);

    if evidence_states.is_empty() {
        blockers.push("insufficient_evidence".to_string());
        return unknown_result(
            rejected_before_argmax,
            Vec::new(),
            blockers,
            Decision::Unknown,
        );
    }
    if evidence_states.len() > 1 {
        blockers.push("contradictory_evidence".to_string());
        return unknown_result(
            rejected_before_argmax,
            evidence_states,
            blockers,
            Decision::Block,
        );
    }
    if evidence_states[0] != expected_state {
        blockers.push("event_evidence_mismatch".to_string());
        return unknown_result(
            rejected_before_argmax,
            evidence_states,
            blockers,
            Decision::Block,
        );
    }

    let selected = argmax_id(&legal_candidates);
    if let Some(candidate) = selected {
        if candidate.state != expected_state {
            blockers.push("argmax_policy_mismatch".to_string());
            return unknown_result(
                rejected_before_argmax,
                vec![expected_state, candidate.state],
                blockers,
                Decision::Block,
            );
        }
    }

    RouteResult {
        schema: "omnipulse_kairos_typed_route_v1",
        engine: "PulseStatePolicy",
        semantic_governor: "OmniPulse",
        operator: "AVAEON Codex",
        decision: Decision::Route,
        state: expected_state,
        policy: policy(expected_state),
        selected_candidate: selected.map(|candidate| candidate.id.clone()),
        rejected_before_argmax,
        protected_alternatives: Vec::new(),
        blockers,
        chain: CHAIN,
    }
}

fn unknown_result(
    rejected_before_argmax: Vec<String>,
    protected_alternatives: Vec<PulseState>,
    blockers: Vec<String>,
    decision: Decision,
) -> RouteResult {
    RouteResult {
        schema: "omnipulse_kairos_typed_route_v1",
        engine: "PulseStatePolicy",
        semantic_governor: "OmniPulse",
        operator: "AVAEON Codex",
        decision,
        state: PulseState::Unknown,
        policy: policy(PulseState::Unknown),
        selected_candidate: None,
        rejected_before_argmax,
        protected_alternatives,
        blockers,
        chain: CHAIN,
    }
}

fn read_request() -> Result<RouteRequest, String> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let raw = if args.first().is_some_and(|arg| arg == "route") && args.len() > 1 {
        args[1..].join(" ")
    } else {
        let mut input = String::new();
        io::stdin()
            .read_to_string(&mut input)
            .map_err(|error| error.to_string())?;
        input
    };
    serde_json::from_str(&raw).map_err(|error| format!("typed route JSON required: {error}"))
}

fn main() {
    let request = read_request().unwrap_or_else(|error| {
        eprintln!("BLOCKED: {error}");
        std::process::exit(2);
    });
    let result = route(&request);
    println!(
        "{}",
        serde_json::to_string_pretty(&result).expect("route result serializes")
    );
    if result.decision == Decision::Block {
        std::process::exit(3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(event: Option<EventKind>, current_state: PulseState) -> RouteRequest {
        RouteRequest {
            current_state,
            event,
            evidence: Vec::new(),
            candidates: Vec::new(),
            payload: None,
        }
    }

    #[test]
    fn lexical_payload_does_not_create_truth() {
        for payload in ["derive the morphism", "catastrophic tropism"] {
            let mut input = request(None, PulseState::Ico);
            input.payload = Some(payload.to_string());
            let result = route(&input);
            assert_eq!(result.state, PulseState::Unknown);
            assert_eq!(result.decision, Decision::Unknown);
        }
    }

    #[test]
    fn no_event_preserves_current_state() {
        let result = route(&request(Some(EventKind::NoEvent), PulseState::Dodeca));
        assert_eq!(result.state, PulseState::Dodeca);
        assert_eq!(result.decision, Decision::Retain);
    }

    #[test]
    fn contradictory_evidence_blocks() {
        let mut input = request(Some(EventKind::CodeEvidence), PulseState::Rhombic);
        input.evidence = vec![
            StateEvidence {
                evidence_ref: "test:a".to_string(),
                supports: PulseState::Ico,
            },
            StateEvidence {
                evidence_ref: "test:b".to_string(),
                supports: PulseState::Sanctuary,
            },
        ];
        let result = route(&input);
        assert_eq!(result.state, PulseState::Unknown);
        assert_eq!(result.decision, Decision::Block);
        assert_eq!(
            result.protected_alternatives,
            vec![PulseState::Ico, PulseState::Sanctuary]
        );
    }

    #[test]
    fn insufficient_evidence_is_unknown() {
        let result = route(&request(Some(EventKind::StateTransition), PulseState::Ico));
        assert_eq!(result.state, PulseState::Unknown);
        assert_eq!(result.decision, Decision::Unknown);
    }

    #[test]
    fn illegal_high_score_is_rejected_before_argmax() {
        let mut input = request(Some(EventKind::CodeEvidence), PulseState::Rhombic);
        input.evidence = vec![StateEvidence {
            evidence_ref: "test:typed".to_string(),
            supports: PulseState::Ico,
        }];
        input.candidates = vec![
            RouteCandidate {
                id: "illegal".to_string(),
                state: PulseState::Sanctuary,
                score: 1_000.0,
                legal: false,
                evidence_refs: vec!["test:illegal".to_string()],
            },
            RouteCandidate {
                id: "legal".to_string(),
                state: PulseState::Ico,
                score: 1.0,
                legal: true,
                evidence_refs: vec!["test:typed".to_string()],
            },
        ];
        let result = route(&input);
        assert_eq!(result.selected_candidate.as_deref(), Some("legal"));
        assert_eq!(result.rejected_before_argmax, vec!["illegal"]);
    }

    #[test]
    fn self_declared_legality_without_matching_evidence_is_rejected() {
        let mut input = request(Some(EventKind::CodeEvidence), PulseState::Rhombic);
        input.evidence = vec![StateEvidence {
            evidence_ref: "test:ico".to_string(),
            supports: PulseState::Ico,
        }];
        input.candidates = vec![RouteCandidate {
            id: "forged".to_string(),
            state: PulseState::Ico,
            score: 100.0,
            legal: true,
            evidence_refs: vec!["test:not-present".to_string()],
        }];
        let result = route(&input);
        assert_eq!(result.decision, Decision::Route);
        assert_eq!(result.selected_candidate, None);
        assert_eq!(result.rejected_before_argmax, vec!["forged"]);
    }

    #[test]
    fn provider_or_carrier_is_not_part_of_semantic_input() {
        let json = r#"{"current_state":"ico","event":"no_event"}"#;
        let parsed: RouteRequest = serde_json::from_str(json).unwrap();
        assert_eq!(route(&parsed).decision, Decision::Retain);
    }
}
