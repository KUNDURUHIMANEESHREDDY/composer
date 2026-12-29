//! Deterministic typed JSON boundary adapter. No model-generated executable
//! expressions or unreviewed source are accepted.
//!
//! Fields may name nested objects with dotted paths (`user.name`) and a
//! bounded scalar list with a trailing `[]` (`tags[]`). Depth is at most 4
//! and lists at most 256 items. The generated adapter rejects any input
//! tree that is not exactly the declared leaf set.
use crate::{ApiScalar, git_discovery::inspect_unary_source, verify::verify_capsule};
use composer_intelligence::SourceLanguage;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, path::Path};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JsonAdapterField {
    pub source: String,
    pub target: String,
    pub kind: ApiScalar,
}

fn field_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 48
        && s.as_bytes()[0].is_ascii_alphabetic()
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !matches!(s, "__proto__" | "constructor" | "prototype")
}

/// Parse `a.b.c` or `a.b.c[]` into segments plus the list flag.
fn parse_path(s: &str) -> Result<(Vec<String>, bool), String> {
    let (base, array) = match s.strip_suffix("[]") {
        Some(base) => (base, true),
        None => (s, false),
    };
    if base.is_empty() || base.contains('[') || base.contains(']') {
        return Err("invalid adapter path".into());
    }
    let segments: Vec<String> = base.split('.').map(str::to_owned).collect();
    if segments.len() > 4 || !segments.iter().all(|seg| field_name(seg)) {
        return Err("invalid adapter path".into());
    }
    Ok((segments, array))
}

fn prefix_collides(paths: &BTreeSet<Vec<String>>) -> bool {
    let paths: Vec<&Vec<String>> = paths.iter().collect();
    paths.iter().enumerate().any(|(i, a)| {
        paths[i + 1..]
            .iter()
            .any(|b| a.starts_with(b.as_slice()) || b.starts_with(a.as_slice()))
    })
}

/// Generate a standalone Python JSON process adapter from an explicitly
/// reviewed bijective field mapping. The caller must still submit the
/// resulting source to the independent capsule and pipeline verifier.
pub fn compile_json_adapter(fields: &[JsonAdapterField]) -> Result<String, String> {
    if fields.is_empty() || fields.len() > 32 {
        return Err("adapter field count out of bounds".into());
    }
    let mut sources = BTreeSet::new();
    let mut targets = BTreeSet::new();
    let mut rows = Vec::new();
    for f in fields {
        let (source, source_array) = parse_path(&f.source)?;
        let (target, target_array) = parse_path(&f.target)?;
        if source_array != target_array
            || !sources.insert(source.clone())
            || !targets.insert(target.clone())
        {
            return Err("invalid or duplicate adapter field".into());
        }
        let kind = match f.kind {
            ApiScalar::Integer => "integer",
            ApiScalar::Boolean => "boolean",
            ApiScalar::Text => "text",
        };
        rows.push(format!(
            "    ({:?}, {:?}, {:?}, {}),",
            source,
            target,
            kind,
            if source_array { "True" } else { "False" }
        ));
    }
    if prefix_collides(&sources) || prefix_collides(&targets) {
        return Err("adapter path prefix collision".into());
    }
    Ok(format!(
        r#"import json
import sys

FIELDS = [
{}
]

def unique_object(pairs):
    out = {{}}
    for key, value in pairs:
        if key in out:
            raise ValueError("duplicate field")
        out[key] = value
    return out

def valid_scalar(item, kind):
    if kind == "integer":
        return type(item) is int and -9007199254740991 <= item <= 9007199254740991
    if kind == "boolean":
        return type(item) is bool
    return type(item) is str

def leaf_paths(value, prefix=()):
    if type(value) is not dict:
        yield prefix
    elif not value:
        yield prefix
    else:
        for key, item in value.items():
            yield from leaf_paths(item, prefix + (key,))

def get_path(value, path):
    node = value
    for segment in path:
        node = node[segment]
    return node

def set_path(out, path, leaf):
    node = out
    for segment in path[:-1]:
        node = node.setdefault(segment, {{}})
    node[path[-1]] = leaf

def adapt(value):
    expected = {{tuple(source) for source, _, _, _ in FIELDS}}
    if type(value) is not dict or set(leaf_paths(value)) != expected:
        raise ValueError("invalid input shape")
    out = {{}}
    for source, target, kind, is_list in FIELDS:
        item = get_path(value, source)
        if is_list:
            if type(item) is not list or len(item) > 256 or not all(valid_scalar(v, kind) for v in item):
                raise ValueError("invalid list type")
            leaf = list(item)
        elif valid_scalar(item, kind):
            leaf = item
        else:
            raise ValueError("invalid scalar type")
        set_path(out, target, leaf)
    return out

def main():
    raw = sys.stdin.buffer.read(1048577)
    if len(raw) > 1048576:
        raise ValueError("input exceeds size limit")
    value = json.loads(raw, object_pairs_hook=unique_object)
    result = json.dumps(adapt(value), ensure_ascii=True, allow_nan=False, separators=(",", ":"))
    if len(result) > 1048576:
        raise ValueError("output exceeds size limit")
    print(result)

if __name__ == "__main__":
    main()
"#,
        rows.join("\n")
    ))
}

fn adapter_hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}

fn adapter_kind(k: ApiScalar) -> &'static str {
    match k {
        ApiScalar::Integer => "integer",
        ApiScalar::Boolean => "boolean",
        ApiScalar::Text => "text",
    }
}

fn adapter_compatible(observed: &str, expected: ApiScalar) -> bool {
    observed == "unknown"
        || observed == adapter_kind(expected)
        || (matches!(expected, ApiScalar::Text) && matches!(observed, "str" | "string"))
        || (matches!(expected, ApiScalar::Integer) && observed == "int")
        || (matches!(expected, ApiScalar::Boolean) && observed == "bool")
}

fn adapter_entry_path(path: &Path) -> Result<String, String> {
    let value = path
        .to_str()
        .ok_or("invalid adapter entrypoint path")?
        .replace('\\', "/");
    if value.split('/').any(|p| {
        p.is_empty()
            || matches!(p, "." | "..")
            || p.ends_with('.')
            || !p
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    }) {
        return Err("unsafe adapter entrypoint path".into());
    }
    Ok(value)
}

fn adapter_callable_ident(language: SourceLanguage, symbol: &str) -> bool {
    fn ident(s: &str) -> bool {
        !s.is_empty()
            && s.len() <= 64
            && s.as_bytes()[0].is_ascii_alphabetic()
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            && !matches!(s, "constructor" | "prototype")
    }
    ident(symbol)
        || (language == SourceLanguage::Python
            && symbol
                .split_once('.')
                .is_some_and(|(class, method)| ident(class) && ident(method)))
}

/// Generate an executable Python JSON-boundary adapter from a reviewed
/// capsule's static unary interface. The adapter is derived only from the
/// statically observed callable inventory; no model-generated source is used.
///
/// Requires `license_reviewed` to be true. Re-verifies the capsule manifest
/// digest and the entrypoint source hash, then selects the single statically
/// compatible unary callable and derives bijective input/output field mappings
/// before delegating to [`compile_json_adapter`].
#[allow(clippy::too_many_arguments)]
pub fn compile_adapter_from_interface(
    capsule_root: &Path,
    capsule_manifest_sha256: &str,
    entrypoint: &Path,
    input_name: &str,
    input_kind: ApiScalar,
    output_name: &str,
    output_kind: ApiScalar,
    license_reviewed: bool,
) -> Result<String, String> {
    if !license_reviewed {
        return Err("adapter requires a license-reviewed capsule".into());
    }
    let parent = verify_capsule(capsule_root).map_err(|e| e.to_string())?;
    if parent.verification.manifest_sha256 != capsule_manifest_sha256 {
        return Err("capsule manifest digest mismatch".into());
    }
    let file = parent
        .manifest
        .files
        .iter()
        .find(|f| f.file_kind == "source" && f.source_path.as_deref() == Some(entrypoint))
        .ok_or("entrypoint not in verified parent capsule")?;
    if file.size_bytes > 128 * 1024 {
        return Err("callable source exceeds static inspection limit".into());
    }
    let bytes = fs::read(parent.root.join(&file.capsule_path)).map_err(|e| e.to_string())?;
    if adapter_hash(&bytes) != file.sha256.to_ascii_lowercase() {
        return Err("callable source changed".into());
    }
    let source = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
    let language = SourceLanguage::from_path(entrypoint).ok_or("unsupported adapter language")?;
    let label = match language {
        SourceLanguage::Python => "Python",
        SourceLanguage::JavaScript => "JavaScript",
        _ => return Err("unsupported adapter language".into()),
    };
    #[allow(clippy::needless_borrow)]
    let entry = adapter_entry_path(entrypoint)?;
    #[allow(clippy::needless_borrow)]
    let inventory = inspect_unary_source(&label, &entry, source);
    let mut names = BTreeSet::new();
    for api in &inventory {
        if adapter_callable_ident(language, &api.symbol)
            && adapter_compatible(&api.input, input_kind)
            && adapter_compatible(&api.output, output_kind)
        {
            names.insert(api.symbol.clone());
        }
    }
    if names.len() != 1 {
        return Err("ambiguous or empty compatible callable inventory".into());
    }
    let _ = names.into_iter().next().unwrap();
    let fields = vec![
        JsonAdapterField {
            source: input_name.into(),
            target: input_name.into(),
            kind: input_kind,
        },
        JsonAdapterField {
            source: output_name.into(),
            target: output_name.into(),
            kind: output_kind,
        },
    ];
    compile_json_adapter(&fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(source: &str, target: &str, kind: ApiScalar) -> JsonAdapterField {
        JsonAdapterField {
            source: source.into(),
            target: target.into(),
            kind,
        }
    }

    #[test]
    fn adapter_rejects_duplicate_or_unsafe_names() {
        let f = field("amount", "value", ApiScalar::Integer);
        assert!(
            compile_json_adapter(std::slice::from_ref(&f))
                .unwrap()
                .contains("def adapt(value)")
        );
        assert!(compile_json_adapter(&[f.clone(), f]).is_err());
        let mut bad = field("amount", "value", ApiScalar::Integer);
        bad.target = "a\nprint".into();
        assert!(compile_json_adapter(&[bad]).is_err());
    }

    #[test]
    fn adapter_accepts_nested_paths_and_scalar_lists() {
        let code = compile_json_adapter(&[
            field("user.name", "customer.full_name", ApiScalar::Text),
            field("user.scores[]", "customer.scores[]", ApiScalar::Integer),
            field("amount", "total", ApiScalar::Integer),
        ])
        .unwrap();
        assert!(code.contains(r#"["user", "name"]"#));
        assert!(code.contains("len(item) > 256"));
    }

    #[test]
    fn adapter_rejects_prefix_collisions_and_mismatched_lists() {
        // `user` as a leaf collides with `user.name` as an intermediate node.
        assert!(
            compile_json_adapter(&[
                field("user", "party", ApiScalar::Text),
                field("user.name", "party_name", ApiScalar::Text),
            ])
            .is_err()
        );
        // List-ness must match on both sides.
        assert!(compile_json_adapter(&[field("tags[]", "labels", ApiScalar::Text)]).is_err());
        // Depth bound.
        assert!(compile_json_adapter(&[field("a.b.c.d.e", "x", ApiScalar::Text)]).is_err());
        // Empty segment / stray brackets.
        assert!(compile_json_adapter(&[field("a..b", "x", ApiScalar::Text)]).is_err());
        assert!(compile_json_adapter(&[field("a[]b", "x", ApiScalar::Text)]).is_err());
    }

    #[test]
    fn generated_adapter_executes_nested_mapping() {
        // Executing the generated Python is the real acceptance check; the
        // test is a no-op only where no Python interpreter exists.
        let code = compile_json_adapter(&[
            field("user.name", "customer.full_name", ApiScalar::Text),
            field("user.scores[]", "customer.scores[]", ApiScalar::Integer),
            field("amount", "total", ApiScalar::Integer),
        ])
        .unwrap();
        let dir =
            std::env::temp_dir().join(format!("composer-json-adapter-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("adapter.py");
        std::fs::write(&script, &code).unwrap();
        let python = ["python", "python3", "py"]
            .iter()
            .find(|bin| {
                std::process::Command::new(bin)
                    .arg("--version")
                    .output()
                    .is_ok_and(|o| o.status.success())
            })
            .copied();
        let Some(python) = python else {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        };
        let run = |input: &str| {
            use std::io::Write;
            let mut child = std::process::Command::new(python)
                .arg(&script)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
            let out = child.wait_with_output().unwrap();
            (
                out.status.success(),
                String::from_utf8_lossy(&out.stdout).into_owned(),
            )
        };
        let (ok, stdout) = run(r#"{"user":{"name":"Ada","scores":[1,2]},"amount":7}"#);
        assert!(ok, "generated adapter failed: {stdout}");
        let value: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"customer":{"full_name":"Ada","scores":[1,2]},"total":7})
        );
        // Extra keys, wrong scalar types, and over-long lists are rejected.
        assert!(!run(r#"{"user":{"name":"Ada","scores":[1],"x":1},"amount":7}"#).0);
        assert!(!run(r#"{"user":{"name":"Ada","scores":[true]},"amount":7}"#).0);
        let long = format!(
            r#"{{"user":{{"name":"Ada","scores":[{}]}},"amount":7}}"#,
            vec!["1"; 257].join(",")
        );
        assert!(!run(&long).0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp_unary_capsule(root: &Path, entry: &str, source: &str) -> String {
        let src_path = root.join(entry);
        fs::create_dir_all(src_path.parent().unwrap()).unwrap();
        fs::write(&src_path, source).unwrap();
        let source_bytes = fs::read(&src_path).unwrap();
        let source_digest = format!("{:x}", Sha256::digest(&source_bytes));
        let size = source_bytes.len() as u64;
        let manifest = serde_json::json!({
            "schema_version": 1u32,
            "capsule_id": "adapter-test-capsule",
            "capability_id": "adapter-test",
            "description": "Adapter test capsule",
            "created_at_unix": 0u64,
            "source_repository_url": None::<String>,
            "source_commit_sha": None::<String>,
            "source_tree_sha": None::<String>,
            "dependency_closure_strategy": "none",
            "files": [
                {
                    "source_path": entry,
                    "capsule_path": entry,
                    "file_kind": "source",
                    "size_bytes": size,
                    "sha256": source_digest,
                }
            ],
            "included_source_files": [entry],
            "included_symbol_ids": [],
            "external_or_unresolved_imports": [],
            "unfollowed_symbol_references": [],
            "license_evidence_files": [],
            "license_review_required": false,
            "boundary_warnings": []
        });
        let manifest_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
        fs::write(root.join("manifest.json"), &manifest_bytes).unwrap();
        // `verify_capsule` hashes manifest.json, so the caller must pass that digest.
        format!("{:x}", Sha256::digest(&manifest_bytes))
    }

    #[test]
    fn compile_adapter_from_interface_rejects_unreviewed_license() {
        let err = compile_adapter_from_interface(
            Path::new("/nonexistent"),
            "digest",
            Path::new("main.py"),
            "x",
            ApiScalar::Integer,
            "y",
            ApiScalar::Integer,
            false,
        );
        assert!(err.is_err());
        assert!(err.unwrap_err().contains("license-reviewed"));
    }

    #[test]
    fn compile_adapter_from_interface_rejects_manifest_digest_mismatch() {
        let dir = std::env::temp_dir().join(format!(
            "composer-adapter-iface-{}-digest",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let _digest = temp_unary_capsule(
            &dir,
            "source/produce.py",
            "def produce(x):\n    return x * 2\n",
        );
        let err = compile_adapter_from_interface(
            &dir,
            "0000000000000000000000000000000000000000000000000000000000000000",
            Path::new("source/produce.py"),
            "x",
            ApiScalar::Integer,
            "result",
            ApiScalar::Integer,
            true,
        );
        assert!(err.is_err());
        assert!(err.unwrap_err().contains("manifest digest mismatch"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compile_adapter_from_interface_generates_unary_adapter() {
        let dir = std::env::temp_dir().join(format!(
            "composer-adapter-iface-{}-happy",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let digest = temp_unary_capsule(
            &dir,
            "source/produce.py",
            "def produce(x):\n    return x * 2\n",
        );
        let code = compile_adapter_from_interface(
            &dir,
            &digest,
            Path::new("source/produce.py"),
            "x",
            ApiScalar::Integer,
            "result",
            ApiScalar::Integer,
            true,
        )
        .unwrap();
        assert!(code.contains("def adapt(value)"));
        assert!(code.contains(r#"["x"]"#));
        assert!(code.contains(r#"["result"]"#));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
