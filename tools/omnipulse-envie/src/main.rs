use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const PERMIT_SCHEMA: &str = "omnipulse_envie_evidence_permit_v1";
const POINTER_SCHEMA: &str = "omnipulse_envie_latest_pointer_v1";
const LEDGER_SCHEMA: &str = "omnipulse_envie_ledger_event_v1";
const EXPIRY_SECONDS: u64 = 7200;
const PUBLIC_SENSITIVE_NAME_EXCEPTIONS: &[&str] = &["aeon_token_sentinel.py"];
const FORBIDDEN_ROOT_MARKERS: &[&str] = &["private_7emple_se7h"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum OperationKind {
    Read,
    Search,
    Write,
    Modify,
    Commit,
    Claim,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct EvidencePermit {
    schema: String,
    version: String,
    operation_id: String,
    nonce: String,
    kind: OperationKind,
    exact_head: String,
    branch: String,
    declared_files: Vec<String>,
    staged_diff_sha256: String,
    created_at_epoch: u64,
    expiry: u64,
    evidence_refs: Vec<String>,
    allowed: bool,
    blockers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LatestPointer {
    schema: String,
    nonce: String,
    permit_path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LedgerEventKind {
    Preflight,
    Consumed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LedgerEvent {
    schema: String,
    event: LedgerEventKind,
    timestamp: u64,
    operation_id: String,
    nonce: String,
    permit_sha256: String,
    allowed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OperationContext {
    operation_id: String,
    exact_head: String,
    branch: String,
    declared_files: Vec<String>,
    staged_diff_sha256: String,
    now: u64,
    consumed: bool,
    expected_kind: Option<OperationKind>,
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock after UNIX epoch")
        .as_secs()
}

fn die(message: &str) -> ! {
    eprintln!("BLOCKED: {message}");
    std::process::exit(3);
}

fn run(program: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    Command::new(program)
        .args(args)
        .output()
        .map_err(|error| error.to_string())
        .and_then(|output| {
            if output.status.success() {
                Ok(output.stdout)
            } else {
                Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
            }
        })
}

fn run_text(program: &str, args: &[&str]) -> Result<String, String> {
    run(program, args).map(|bytes| String::from_utf8_lossy(&bytes).trim().to_string())
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn arg_value(args: &[String], key: &str) -> Option<String> {
    args.windows(2)
        .find(|window| window[0] == key)
        .map(|window| window[1].clone())
}

fn arg_or_env(args: &[String], key: &str, env_key: &str) -> Option<String> {
    arg_value(args, key).or_else(|| env::var(env_key).ok())
}

fn repeated_values(args: &[String], key: &str) -> Vec<String> {
    args.windows(2)
        .filter(|window| window[0] == key)
        .map(|window| window[1].clone())
        .collect()
}

fn arg_files(args: &[String]) -> Vec<String> {
    let mut files = Vec::new();
    let mut capture = false;
    for argument in args {
        if argument == "--files" {
            capture = true;
            continue;
        }
        if capture {
            if argument.starts_with("--") {
                break;
            }
            files.push(argument.clone());
        }
    }
    files
}

fn git_root(repo: &str) -> PathBuf {
    let root = run_text("git", &["-C", repo, "rev-parse", "--show-toplevel"])
        .unwrap_or_else(|_| die("not inside a git repository"));
    PathBuf::from(root)
}

fn git_head(repo: &Path) -> String {
    run_text("git", &["-C", &repo.to_string_lossy(), "rev-parse", "HEAD"])
        .unwrap_or_else(|_| die("HEAD unavailable"))
}

fn git_branch(repo: &Path) -> String {
    run_text(
        "git",
        &["-C", &repo.to_string_lossy(), "branch", "--show-current"],
    )
    .unwrap_or_default()
}

fn staged_diff_sha256(repo: &Path) -> String {
    let bytes = run(
        "git",
        &[
            "-C",
            &repo.to_string_lossy(),
            "diff",
            "--cached",
            "--binary",
            "--no-ext-diff",
        ],
    )
    .unwrap_or_else(|_| die("staged diff unavailable"));
    sha256(&bytes)
}

fn staged_files(repo: &Path) -> Vec<String> {
    run_text(
        "git",
        &[
            "-C",
            &repo.to_string_lossy(),
            "diff",
            "--cached",
            "--name-only",
        ],
    )
    .unwrap_or_default()
    .lines()
    .map(ToString::to_string)
    .collect()
}

fn normalize_files(repo: &Path, files: Vec<String>) -> Result<Vec<String>, String> {
    let mut normalized = Vec::new();
    for file in files {
        let path = Path::new(&file);
        let relative = if path.is_absolute() {
            path.strip_prefix(repo)
                .map_err(|_| format!("declared file outside repository: {file}"))?
        } else {
            path
        };
        let mut safe_relative = PathBuf::new();
        for component in relative.components() {
            match component {
                Component::Normal(value) => safe_relative.push(value),
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(format!("unsafe declared file: {file}"));
                }
            }
        }
        let mut cursor = repo.to_path_buf();
        for component in safe_relative.components() {
            cursor.push(component.as_os_str());
            if fs::symlink_metadata(&cursor).is_ok_and(|metadata| metadata.file_type().is_symlink())
            {
                return Err(format!("symlink declared file refused: {file}"));
            }
        }
        let value = safe_relative.to_string_lossy().replace('\\', "/");
        if value.is_empty() || value == "." {
            return Err("empty declared file".to_string());
        }
        normalized.push(value);
    }
    normalized.sort();
    normalized.dedup();
    Ok(normalized)
}

fn sensitive(files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|file| {
            let lower = file.to_lowercase();
            let name = Path::new(&lower)
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("");
            if PUBLIC_SENSITIVE_NAME_EXCEPTIONS.contains(&name) {
                return false;
            }
            let source_code = Path::new(name)
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|extension| {
                    matches!(
                        extension,
                        "c" | "cc" | "cpp" | "go" | "java" | "js" | "jsx" | "py"
                            | "rb" | "rs" | "sh" | "ts" | "tsx"
                    )
                });
            lower.contains(".env")
                || lower.contains("auth.json")
                || (lower.contains("token") && !source_code)
                || lower.contains("secret")
                || FORBIDDEN_ROOT_MARKERS
                    .iter()
                    .any(|marker| lower.contains(marker))
        })
        .cloned()
        .collect()
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 160
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn evidence_dir(repo: &Path) -> PathBuf {
    repo.join(".aeon").join("envie")
}

fn permit_path(repo: &Path, nonce: &str) -> PathBuf {
    evidence_dir(repo)
        .join("permits")
        .join(format!("{nonce}.json"))
}

fn ledger_path(repo: &Path) -> PathBuf {
    evidence_dir(repo).join("preflight-ledger.jsonl")
}

fn latest_path(repo: &Path) -> PathBuf {
    evidence_dir(repo).join("latest.envie.json")
}

fn random_nonce() -> String {
    let mut bytes = [0_u8; 16];
    if File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .is_ok()
    {
        return bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    }
    sha256(format!("{}:{}", now_epoch(), std::process::id()).as_bytes())[..32].to_string()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let payload = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    fs::write(path, payload).map_err(|error| error.to_string())
}

fn append_ledger(repo: &Path, event: &LedgerEvent) -> Result<(), String> {
    fs::create_dir_all(evidence_dir(repo)).map_err(|error| error.to_string())?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(ledger_path(repo))
        .map_err(|error| error.to_string())?;
    let payload = serde_json::to_string(event).map_err(|error| error.to_string())?;
    writeln!(file, "{payload}").map_err(|error| error.to_string())
}

fn permit_digest(permit: &EvidencePermit) -> String {
    sha256(&serde_json::to_vec(permit).expect("permit serializes"))
}

fn nonce_consumed(repo: &Path, nonce: &str) -> Result<bool, String> {
    if evidence_dir(repo)
        .join("consumed")
        .join(format!("{nonce}.json"))
        .exists()
    {
        return Ok(true);
    }
    let path = ledger_path(repo);
    if !path.exists() {
        return Ok(false);
    }
    let ledger = fs::read_to_string(path).map_err(|error| error.to_string())?;
    for (index, line) in ledger.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let event: LedgerEvent = serde_json::from_str(line)
            .map_err(|error| format!("invalid ledger line {}: {error}", index + 1))?;
        if event.event == LedgerEventKind::Consumed && event.nonce == nonce {
            return Ok(true);
        }
    }
    Ok(false)
}

fn recorded_preflight_digest(repo: &Path, nonce: &str) -> Result<Option<String>, String> {
    let path = ledger_path(repo);
    if !path.exists() {
        return Ok(None);
    }
    let ledger = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let mut digest = None;
    for (index, line) in ledger.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let event: LedgerEvent = serde_json::from_str(line)
            .map_err(|error| format!("invalid ledger line {}: {error}", index + 1))?;
        if event.event == LedgerEventKind::Preflight && event.nonce == nonce {
            if digest.is_some() {
                return Err("duplicate preflight nonce in ledger".to_string());
            }
            digest = Some(event.permit_sha256);
        }
    }
    Ok(digest)
}

fn operation_id_seen(repo: &Path, operation_id: &str) -> Result<bool, String> {
    let path = ledger_path(repo);
    if !path.exists() {
        return Ok(false);
    }
    let ledger = fs::read_to_string(path).map_err(|error| error.to_string())?;
    for (index, line) in ledger.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let event: LedgerEvent = serde_json::from_str(line)
            .map_err(|error| format!("invalid ledger line {}: {error}", index + 1))?;
        if event.event == LedgerEventKind::Preflight && event.operation_id == operation_id {
            return Ok(true);
        }
    }
    Ok(false)
}

fn read_permit(repo: &Path, nonce: &str) -> Result<EvidencePermit, String> {
    if !valid_identifier(nonce) {
        return Err("invalid nonce".to_string());
    }
    let payload = fs::read_to_string(permit_path(repo, nonce))
        .map_err(|error| format!("permit unavailable: {error}"))?;
    serde_json::from_str(&payload).map_err(|error| format!("invalid typed permit JSON: {error}"))
}

fn validate_permit(permit: &EvidencePermit, context: &OperationContext) -> Vec<String> {
    let mut blockers = Vec::new();
    if permit.schema != PERMIT_SCHEMA {
        blockers.push("invalid_schema".to_string());
    }
    if !permit.allowed {
        blockers.push("permit_denied".to_string());
    }
    if permit.operation_id != context.operation_id {
        blockers.push("operation_id_mismatch".to_string());
    }
    if permit.exact_head != context.exact_head {
        blockers.push("stale_head".to_string());
    }
    if permit.branch != context.branch {
        blockers.push("stale_branch".to_string());
    }
    if permit.declared_files != context.declared_files {
        blockers.push("file_set_mutation".to_string());
    }
    if permit.staged_diff_sha256 != context.staged_diff_sha256 {
        blockers.push("stale_staged_diff".to_string());
    }
    if context.now > permit.expiry {
        blockers.push("expired_permit".to_string());
    }
    if context.consumed {
        blockers.push("replayed_nonce".to_string());
    }
    if permit.evidence_refs.is_empty() {
        blockers.push("missing_evidence_refs".to_string());
    }
    if context
        .expected_kind
        .is_some_and(|kind| permit.kind != kind)
    {
        blockers.push("operation_kind_mismatch".to_string());
    }
    blockers
}

fn operation_context(
    repo: &Path,
    operation_id: String,
    files: Vec<String>,
    nonce: &str,
    expected_kind: Option<OperationKind>,
) -> OperationContext {
    OperationContext {
        operation_id,
        exact_head: git_head(repo),
        branch: git_branch(repo),
        declared_files: normalize_files(repo, files).unwrap_or_else(|error| die(&error)),
        staged_diff_sha256: staged_diff_sha256(repo),
        now: now_epoch(),
        consumed: nonce_consumed(repo, nonce).unwrap_or_else(|error| die(&error)),
        expected_kind,
    }
}

fn consume(repo: &Path, permit: &EvidencePermit) {
    let event = LedgerEvent {
        schema: LEDGER_SCHEMA.to_string(),
        event: LedgerEventKind::Consumed,
        timestamp: now_epoch(),
        operation_id: permit.operation_id.clone(),
        nonce: permit.nonce.clone(),
        permit_sha256: permit_digest(permit),
        allowed: true,
    };
    let marker_path = evidence_dir(repo)
        .join("consumed")
        .join(format!("{}.json", permit.nonce));
    if let Some(parent) = marker_path.parent() {
        fs::create_dir_all(parent).unwrap_or_else(|error| die(&error.to_string()));
    }
    let marker_payload = serde_json::to_vec_pretty(&event).expect("consume event serializes");
    let mut marker = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&marker_path)
        .unwrap_or_else(|_| die("replayed_nonce"));
    marker
        .write_all(&marker_payload)
        .unwrap_or_else(|error| die(&error.to_string()));
    append_ledger(repo, &event).unwrap_or_else(|error| die(&error));
}

fn parse_kind(value: &str) -> OperationKind {
    serde_json::from_str(&format!("\"{value}\""))
        .unwrap_or_else(|_| die("invalid --kind; expected read|search|write|modify|commit|claim"))
}

fn cmd_preflight(args: &[String]) {
    let repo_arg = arg_value(args, "--repo").unwrap_or_else(|| die("missing --repo"));
    let operation_id =
        arg_value(args, "--operation-id").unwrap_or_else(|| die("missing --operation-id"));
    let kind = parse_kind(&arg_value(args, "--kind").unwrap_or_else(|| die("missing --kind")));
    let root = git_root(&repo_arg);
    let files = normalize_files(&root, arg_files(args)).unwrap_or_else(|error| die(&error));
    let evidence_refs = repeated_values(args, "--evidence-ref");
    let branch = git_branch(&root);
    let mut blockers = Vec::new();

    if !valid_identifier(&operation_id) {
        blockers.push("invalid_operation_id".to_string());
    }
    if operation_id_seen(&root, &operation_id).unwrap_or_else(|error| die(&error)) {
        blockers.push("operation_id_already_used".to_string());
    }
    if branch.is_empty() {
        blockers.push("branch_unknown".to_string());
    }
    if files.is_empty() {
        blockers.push("declared_files_required".to_string());
    }
    if evidence_refs.is_empty() || evidence_refs.iter().any(|item| item.trim().is_empty()) {
        blockers.push("evidence_refs_required".to_string());
    }
    let sensitive_files = sensitive(&files);
    if !sensitive_files.is_empty() {
        blockers.push(format!("sensitive_targets:{sensitive_files:?}"));
    }
    if matches!(
        kind,
        OperationKind::Write | OperationKind::Modify | OperationKind::Commit
    ) && matches!(branch.as_str(), "main" | "master")
        && env::var("ENVIE_ALLOW_MAIN_WRITE").is_err()
    {
        blockers.push("main_write_requires_explicit_authority".to_string());
    }

    let nonce = random_nonce();
    let created = now_epoch();
    let permit = EvidencePermit {
        schema: PERMIT_SCHEMA.to_string(),
        version: "1.1.0-ENVIE".to_string(),
        operation_id,
        nonce: nonce.clone(),
        kind,
        exact_head: git_head(&root),
        branch,
        declared_files: files,
        staged_diff_sha256: staged_diff_sha256(&root),
        created_at_epoch: created,
        expiry: created + EXPIRY_SECONDS,
        evidence_refs,
        allowed: blockers.is_empty(),
        blockers,
    };
    let path = permit_path(&root, &nonce);
    write_json(&path, &permit).unwrap_or_else(|error| die(&error));
    let pointer = LatestPointer {
        schema: POINTER_SCHEMA.to_string(),
        nonce: nonce.clone(),
        permit_path: path.to_string_lossy().to_string(),
    };
    write_json(&latest_path(&root), &pointer).unwrap_or_else(|error| die(&error));
    let event = LedgerEvent {
        schema: LEDGER_SCHEMA.to_string(),
        event: LedgerEventKind::Preflight,
        timestamp: created,
        operation_id: permit.operation_id.clone(),
        nonce,
        permit_sha256: permit_digest(&permit),
        allowed: permit.allowed,
    };
    append_ledger(&root, &event).unwrap_or_else(|error| die(&error));
    println!(
        "{}",
        serde_json::to_string_pretty(&permit).expect("permit serializes")
    );
    if !permit.allowed {
        std::process::exit(3);
    }
}

fn authorize(
    args: &[String],
    expected_kind: Option<OperationKind>,
    files_override: Option<Vec<String>>,
) {
    let repo_arg = arg_value(args, "--repo").unwrap_or_else(|| die("missing --repo"));
    let operation_id = arg_or_env(args, "--operation-id", "ENVIE_OPERATION_ID")
        .unwrap_or_else(|| die("missing --operation-id/ENVIE_OPERATION_ID"));
    let nonce = arg_or_env(args, "--nonce", "ENVIE_NONCE")
        .unwrap_or_else(|| die("missing --nonce/ENVIE_NONCE"));
    let expected_kind =
        expected_kind.or_else(|| arg_value(args, "--kind").map(|value| parse_kind(&value)));
    let expected_kind = expected_kind.unwrap_or_else(|| die("missing --kind"));
    let root = git_root(&repo_arg);
    let permit = read_permit(&root, &nonce).unwrap_or_else(|error| die(&error));
    let recorded_digest =
        recorded_preflight_digest(&root, &nonce).unwrap_or_else(|error| die(&error));
    if recorded_digest.as_deref() != Some(&permit_digest(&permit)) {
        die("permit_ledger_digest_mismatch");
    }
    let files = files_override.unwrap_or_else(|| arg_files(args));
    let context = operation_context(&root, operation_id, files, &nonce, Some(expected_kind));
    let blockers = validate_permit(&permit, &context);
    if !blockers.is_empty() {
        die(&blockers.join(","));
    }
    consume(&root, &permit);
    println!(
        "ALLOW: operation-bound ENVIE permit consumed ({})",
        permit.operation_id
    );
}

fn cmd_verify_claim(args: &[String]) {
    let claim = arg_value(args, "--claim").unwrap_or_else(|| die("missing --claim"));
    if claim != "score-lift" {
        die("only typed score-lift claims are supported");
    }
    authorize(args, Some(OperationKind::Claim), None);
}

fn cmd_verify_commit(args: &[String]) {
    let repo_arg = arg_value(args, "--repo").unwrap_or_else(|| die("missing --repo"));
    let root = git_root(&repo_arg);
    let files = staged_files(&root);
    authorize(args, Some(OperationKind::Commit), Some(files));
}

fn cmd_status(args: &[String]) {
    let repo_arg = arg_value(args, "--repo").unwrap_or_else(|| die("missing --repo"));
    let root = git_root(&repo_arg);
    let pointer_payload = fs::read_to_string(latest_path(&root))
        .unwrap_or_else(|_| die("latest pointer unavailable"));
    let pointer: LatestPointer = serde_json::from_str(&pointer_payload)
        .unwrap_or_else(|error| die(&format!("invalid latest pointer: {error}")));
    let permit = read_permit(&root, &pointer.nonce).unwrap_or_else(|error| die(&error));
    println!(
        "{}",
        serde_json::to_string_pretty(&permit).expect("permit serializes")
    );
}

fn usage() -> ! {
    eprintln!("Usage:");
    eprintln!("  omnipulse-envie preflight --repo PATH --operation-id ID --kind read|search|write|modify|commit|claim --files FILE... --evidence-ref REF [--evidence-ref REF]");
    eprintln!(
        "  omnipulse-envie authorize --repo PATH --operation-id ID --nonce NONCE --kind KIND --files FILE..."
    );
    eprintln!("  omnipulse-envie verify-claim --repo PATH --operation-id ID --nonce NONCE --claim score-lift --files FILE...");
    eprintln!(
        "  ENVIE_OPERATION_ID=ID ENVIE_NONCE=NONCE omnipulse-envie verify-commit --repo PATH"
    );
    eprintln!("  omnipulse-envie status --repo PATH");
    std::process::exit(2);
}

fn main() {
    let args = env::args().collect::<Vec<_>>();
    match args.get(1).map(String::as_str) {
        Some("preflight") => cmd_preflight(&args),
        Some("authorize") => authorize(&args, None, None),
        Some("verify-claim") => cmd_verify_claim(&args),
        Some("verify-commit") => cmd_verify_commit(&args),
        Some("status") => cmd_status(&args),
        _ => usage(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn permit() -> EvidencePermit {
        EvidencePermit {
            schema: PERMIT_SCHEMA.to_string(),
            version: "1.1.0-ENVIE".to_string(),
            operation_id: "op:A".to_string(),
            nonce: "0123456789abcdef".to_string(),
            kind: OperationKind::Write,
            exact_head: "head-a".to_string(),
            branch: "repair/v11".to_string(),
            declared_files: vec!["tools/a.rs".to_string()],
            staged_diff_sha256: "diff-a".to_string(),
            created_at_epoch: 10,
            expiry: 100,
            evidence_refs: vec!["test:red".to_string()],
            allowed: true,
            blockers: Vec::new(),
        }
    }

    fn context() -> OperationContext {
        OperationContext {
            operation_id: "op:A".to_string(),
            exact_head: "head-a".to_string(),
            branch: "repair/v11".to_string(),
            declared_files: vec!["tools/a.rs".to_string()],
            staged_diff_sha256: "diff-a".to_string(),
            now: 50,
            consumed: false,
            expected_kind: Some(OperationKind::Write),
        }
    }

    fn assert_blocked(
        mut context: OperationContext,
        mutation: impl FnOnce(&mut OperationContext),
        expected: &str,
    ) {
        mutation(&mut context);
        assert!(validate_permit(&permit(), &context).contains(&expected.to_string()));
    }

    #[test]
    fn exact_operation_is_authorized() {
        assert!(validate_permit(&permit(), &context()).is_empty());
    }

    #[test]
    fn permit_a_cannot_authorize_b() {
        assert_blocked(
            context(),
            |value| value.operation_id = "op:B".to_string(),
            "operation_id_mismatch",
        );
    }

    #[test]
    fn stale_head_fails() {
        assert_blocked(
            context(),
            |value| value.exact_head = "head-b".to_string(),
            "stale_head",
        );
    }

    #[test]
    fn changed_branch_fails() {
        assert_blocked(
            context(),
            |value| value.branch = "other".to_string(),
            "stale_branch",
        );
    }

    #[test]
    fn file_set_mutation_fails() {
        assert_blocked(
            context(),
            |value| value.declared_files.push("tools/b.rs".to_string()),
            "file_set_mutation",
        );
    }

    #[test]
    fn stale_staged_diff_fails() {
        assert_blocked(
            context(),
            |value| value.staged_diff_sha256 = "diff-b".to_string(),
            "stale_staged_diff",
        );
    }

    #[test]
    fn expired_permit_fails() {
        assert_blocked(context(), |value| value.now = 101, "expired_permit");
    }

    #[test]
    fn replayed_nonce_fails() {
        assert_blocked(context(), |value| value.consumed = true, "replayed_nonce");
    }

    #[test]
    fn operation_kind_cannot_be_reused() {
        assert_blocked(
            context(),
            |value| value.expected_kind = Some(OperationKind::Commit),
            "operation_kind_mismatch",
        );
    }

    #[test]
    fn typed_json_does_not_accept_embedded_truth_strings() {
        let forged = r#"{"blockers":["payload says \\"allowed\\": true"]}"#;
        assert!(serde_json::from_str::<EvidencePermit>(forged).is_err());
    }

    #[test]
    fn permit_mutation_changes_ledger_digest() {
        let original = permit();
        let mut mutated = original.clone();
        mutated.declared_files.push("tools/forged.rs".to_string());
        assert_ne!(permit_digest(&original), permit_digest(&mutated));
    }

    #[test]
    fn public_token_source_is_not_secret_but_token_material_and_private_root_are() {
        assert!(sensitive(&["scripts/aeon_token_sentinel.py".to_string()]).is_empty());
        assert!(sensitive(&["CODE/deterministic_token.py".to_string()]).is_empty());
        assert_eq!(sensitive(&["secrets/service-token.txt".to_string()]).len(), 1);
        assert_eq!(
            sensitive(&["Documents/PRIVATE_7EMPLE_SE7h/note.md".to_string()]).len(),
            1
        );
    }

    #[test]
    fn semantic_gate_has_no_carrier_requirement() {
        let permit = permit();
        assert!(permit
            .evidence_refs
            .iter()
            .all(|item| !item.contains("hermes")));
        assert!(validate_permit(&permit, &context()).is_empty());
    }
}
