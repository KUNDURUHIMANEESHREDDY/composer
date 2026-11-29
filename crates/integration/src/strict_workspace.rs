//! Shared strict workspace layout for registry batch verification.
//! Explicit member paths only; no silent workspace truncation.
use crate::{
    VerifiedRustError,
    upstream_git::{checked_virtual_member_path, workspace_member_roots},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
#[derive(Debug, Clone)]
pub(crate) struct StrictWorkspace {
    pub target_dir: PathBuf,
    pub relative_dir: PathBuf,
    pub member_roots: Vec<String>,
    pub local_names: BTreeSet<String>,
    local_manifest_paths: BTreeMap<String, String>,
    pub virtual_root: bool,
    pub is_workspace: bool,
}
fn reject(s: &str) -> VerifiedRustError {
    VerifiedRustError::Unsafe(s.into())
}
fn read_manifest(path: &Path) -> Result<toml::Value, VerifiedRustError> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_file() || m.file_type().is_symlink() || m.len() > 1024 * 1024 {
        return Err(reject("unsafe workspace manifest"));
    }
    toml::from_str(&fs::read_to_string(path)?).map_err(|e| VerifiedRustError::Toml(e.to_string()))
}
impl StrictWorkspace {
    pub(crate) fn load(root: &Path, member: Option<&str>) -> Result<Self, VerifiedRustError> {
        let cargo = read_manifest(&root.join("Cargo.toml"))?;
        let is_workspace = cargo.get("workspace").is_some();
        let virtual_root = cargo.get("package").is_none();
        if cargo.get("patch").is_some() || cargo.get("replace").is_some() {
            return Err(reject("strict workspace does not permit package overrides"));
        }
        let member_roots = workspace_member_roots(&cargo)?;
        let relative_dir = member
            .map(checked_virtual_member_path)
            .transpose()?
            .unwrap_or_default();
        if (!is_workspace && member.is_some()) || (virtual_root && member.is_none()) {
            return Err(reject(
                "virtual workspace requires an explicitly selected member",
            ));
        }
        let mut declared = Vec::new();
        if !virtual_root {
            declared.push(PathBuf::new());
        }
        if let Some(members) = cargo
            .get("workspace")
            .and_then(|w| w.get("members"))
            .and_then(toml::Value::as_array)
        {
            for m in members {
                let m = m
                    .as_str()
                    .ok_or_else(|| reject("invalid workspace member"))?;
                if m != "." {
                    declared.push(checked_virtual_member_path(m)?);
                }
            }
        }
        if !declared.contains(&relative_dir) {
            return Err(reject(
                "selected package is not a declared workspace member",
            ));
        }
        let mut local_names = BTreeSet::new();
        let mut local_manifest_paths = BTreeMap::new();
        for d in declared {
            let mut current = root.to_path_buf();
            for component in d.components() {
                current.push(component);
                let meta = fs::symlink_metadata(&current)?;
                if !meta.is_dir() || meta.file_type().is_symlink() {
                    return Err(reject("symlinked workspace member refused"));
                }
            }
            let m = read_manifest(&current.join("Cargo.toml"))?;
            let name = m
                .get("package")
                .and_then(|p| p.get("name"))
                .and_then(toml::Value::as_str)
                .ok_or_else(|| reject("missing member package name"))?;
            if name.is_empty()
                || name.len() > 64
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                || !local_names.insert(name.to_owned())
            {
                return Err(reject("invalid or duplicate member package name"));
            }
            let relative = d.join("Cargo.toml").to_string_lossy().replace('\\', "/");
            local_manifest_paths.insert(name.to_owned(), format!("/work/{relative}"));
        }
        Ok(Self {
            target_dir: root.join(&relative_dir),
            relative_dir,
            member_roots,
            local_names,
            local_manifest_paths,
            virtual_root,
            is_workspace,
        })
    }
    /// Compare the exact declared workspace member paths with Cargo's own
    /// offline metadata. A name match alone is insufficient to admit a local
    /// path dependency outside the explicitly copied members.
    pub(crate) fn verify_metadata(
        &self,
        metadata: &serde_json::Value,
    ) -> Result<(), VerifiedRustError> {
        let members = metadata
            .get("workspace_members")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| reject("missing Cargo workspace member identities"))?;
        let packages = metadata
            .get("packages")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| reject("missing Cargo package metadata"))?;
        if members.len() != self.local_names.len() || packages.len() > 128 {
            return Err(reject(
                "Cargo workspace member count differs from declared layout",
            ));
        }
        let mut seen = BTreeSet::new();
        for package in packages.iter().filter(|p| p["source"].is_null()) {
            let name = package["name"]
                .as_str()
                .ok_or_else(|| reject("missing local package name"))?;
            let id = package["id"]
                .as_str()
                .ok_or_else(|| reject("missing local package identity"))?;
            let path = package["manifest_path"]
                .as_str()
                .ok_or_else(|| reject("missing local package manifest path"))?;
            if self.local_manifest_paths.get(name).map(String::as_str) != Some(path)
                || !members.iter().any(|m| m.as_str() == Some(id))
                || !seen.insert(name.to_owned())
            {
                return Err(reject(
                    "Cargo local package path or membership differs from declared workspace",
                ));
            }
        }
        if seen != self.local_names {
            return Err(reject("Cargo omitted a declared local package"));
        }
        Ok(())
    }
    pub(crate) fn copy(&self, source: &Path, output: &Path) -> Result<(), VerifiedRustError> {
        crate::verified::copy_bounded_target_with_workspace_member(
            source,
            output,
            &self.member_roots,
            self.virtual_root,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_virtual_members_required_and_all_members_recorded() {
        let root = std::env::temp_dir().join(format!(
            "composer-workspace-layout-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(root.join("crates/one")).unwrap();
        fs::create_dir_all(root.join("crates/two")).unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers=['crates/one','crates/two']\n",
        )
        .unwrap();
        for n in ["one", "two"] {
            fs::write(
                root.join("crates").join(n).join("Cargo.toml"),
                format!("[package]\nname='{n}'\nversion='1.0.0'\n"),
            )
            .unwrap();
        }
        assert!(StrictWorkspace::load(&root, None).is_err());
        let valid = StrictWorkspace::load(&root, Some("crates/one")).unwrap();
        assert!(valid.virtual_root && valid.is_workspace);
        assert_eq!(
            valid.local_names,
            BTreeSet::from(["one".into(), "two".into()])
        );
        assert_eq!(valid.target_dir, root.join("crates/one"));
        for bad in ["crates/missing", "crates/../one", "crates/*"] {
            assert!(StrictWorkspace::load(&root, Some(bad)).is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }
}
