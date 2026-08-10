# OMNIPULSE KAIROS v1.1 — typed PulseStatePolicy

KAIROS is dynamic state mediation, not a lexical master router.

Semantic chain:

`SigmaGateFirst → Distinction → LiminalKairos → typed event/evidence → PulseStatePolicy → AdaptiveValveΣ/Argmax_ID → KairosFaber → ProteinReturn`

The CLI accepts typed JSON only:

```bash
omnipulse-kairos route '{
  "current_state":"ico",
  "event":"code_evidence",
  "evidence":[{"evidence_ref":"test:targeted","supports":"ico"}],
  "candidates":[{
    "id":"typed-repair",
    "state":"ico",
    "score":1.0,
    "legal":true,
    "evidence_refs":["test:targeted"]
  }]
}'
```

Laws:

- Text payloads never determine state.
- Explicit `no_event` retains the current state.
- Missing evidence returns `UNKNOWN`.
- Contradictory evidence returns `BLOCK` with protected alternatives preserved.
- Illegal candidates are removed before `Argmax_ID`.
- OmniPulse is the semantic governor; carriers and providers are not routing inputs.
