# OMNIPULSE ENVIE v1.1 — operation-bound evidence gate

Core law:

- No evidence → no claim.
- No preflight → no write.
- No evidence → no score lift.

An `EvidencePermit` binds one authorization to:

- `operation_id`
- one-use `nonce`
- exact `HEAD`
- branch
- normalized declared file set
- staged-diff SHA-256
- expiry
- typed evidence references

`Permit(A) ↛ Permit(B)`.

Create a permit:

```bash
omnipulse-envie preflight \
  --repo /path/to/repo \
  --operation-id repair:v11:write \
  --kind write \
  --files tools/a.rs tools/b.rs \
  --evidence-ref user:pulse \
  --evidence-ref test:red
```

Consume it immediately before the exact operation:

```bash
omnipulse-envie authorize \
  --repo /path/to/repo \
  --operation-id repair:v11:write \
  --nonce <nonce> \
  --kind write \
  --files tools/a.rs tools/b.rs
```

Commit permits are created after staging so the staged-diff hash is exact. The
pre-commit hook receives `ENVIE_OPERATION_ID` and `ENVIE_NONCE` and consumes the
permit once.

Preflights and consumptions are appended to
`.aeon/envie/preflight-ledger.jsonl`. `latest.envie.json` is only a typed pointer
to the newest permit; verification resolves permits by nonce and never treats
the pointer as authority.

Graphify, GitNexus, Hermes, Pi and future carriers may supply evidence refs.
None is a mandatory semantic governor.
