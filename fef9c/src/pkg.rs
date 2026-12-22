use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::borrowck::BorrowChecker;
use crate::codegen::{CompileMode, LlvmEmitter};
use crate::driver::{BuildConfig, build_native};
use crate::effects::EffectChecker;
use crate::ffi_audit::{audit_program, sha256_hex};
use crate::frontend::parse_source;
use crate::modules::load_program_graph_with_deps;
use crate::monomorph::monomorphize_program;
use crate::test_runner::TestRunner;
use crate::typeck::TypeChecker;
use crate::{Program, TypeExpr};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PkgError {
    pub code: &'static str,
    pub severity: &'static str,
    pub stage: &'static str,
    pub message: String,
}

impl PkgError {
    pub fn new(code: &'static str, stage: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: "error",
            stage,
            message: message.into(),
        }
    }

    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({ "code": self.code, "message": self.message }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl SemVer {
    pub fn parse(s: &str) -> Result<Self, String> {
        let clean = s.trim().trim_start_matches('v').split('-').next().unwrap_or("");
        let parts: Vec<&str> = clean.split('.').collect();
        if parts.is_empty() || parts.len() > 3 {
            return Err(format!("Invalid semver `{}`", s));
        }
        let major = parts[0].parse::<u64>().map_err(|_| format!("Invalid semver major in `{}`", s))?;
        let minor = if parts.len() >= 2 {
            parts[1].parse::<u64>().map_err(|_| format!("Invalid semver minor in `{}`", s))?
        } else {
            0
        };
        let patch = if parts.len() == 3 {
            parts[2].parse::<u64>().map_err(|_| format!("Invalid semver patch in `{}`", s))?
        } else {
            0
        };
        Ok(Self { major, minor, patch })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionCmp {
    Any,
    Eq(SemVer),
    Caret(SemVer),
    Tilde(SemVer),
    Gte(SemVer),
    Gt(SemVer),
    Lte(SemVer),
    Lt(SemVer),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionReq {
    pub raw: String,
    pub comparators: Vec<VersionCmp>,
}

impl VersionReq {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let s = raw.trim();
        if s.is_empty() || s == "*" {
            return Ok(Self {
                raw: "*".into(),
                comparators: vec![VersionCmp::Any],
            });
        }
        let mut comparators = Vec::new();
        for part in s.split(',') {
            let p = part.trim();
            if p.is_empty() {
                continue;
            }
            if p == "*" {
                comparators.push(VersionCmp::Any);
            } else if let Some(rest) = p.strip_prefix(">=") {
                comparators.push(VersionCmp::Gte(SemVer::parse(rest)?));
            } else if let Some(rest) = p.strip_prefix("<=") {
                comparators.push(VersionCmp::Lte(SemVer::parse(rest)?));
            } else if let Some(rest) = p.strip_prefix('>') {
                comparators.push(VersionCmp::Gt(SemVer::parse(rest)?));
            } else if let Some(rest) = p.strip_prefix('<') {
                comparators.push(VersionCmp::Lt(SemVer::parse(rest)?));
            } else if let Some(rest) = p.strip_prefix('=') {
                comparators.push(VersionCmp::Eq(SemVer::parse(rest)?));
            } else if let Some(rest) = p.strip_prefix('^') {
                comparators.push(VersionCmp::Caret(SemVer::parse(rest)?));
            } else if let Some(rest) = p.strip_prefix('~') {
                comparators.push(VersionCmp::Tilde(SemVer::parse(rest)?));
            } else {
                comparators.push(VersionCmp::Caret(SemVer::parse(p)?));
            }
        }
        Ok(Self {
            raw: s.to_string(),
            comparators,
        })
    }

    pub fn matches(&self, v: &SemVer) -> bool {
        self.comparators.iter().all(|c| match c {
            VersionCmp::Any => true,
            VersionCmp::Eq(t) => v == t,
            VersionCmp::Gte(t) => v >= t,
            VersionCmp::Gt(t) => v > t,
            VersionCmp::Lte(t) => v <= t,
            VersionCmp::Lt(t) => v < t,
            VersionCmp::Tilde(t) => v >= t && v.major == t.major && v.minor == t.minor,
            VersionCmp::Caret(t) => {
                if v < t {
                    return false;
                }
                if t.major > 0 {
                    v.major == t.major
                } else if t.minor > 0 {
                    v.major == 0 && v.minor == t.minor
                } else {
                    v.major == 0 && v.minor == 0 && v.patch == t.patch
                }
            }
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct DepSpec {
    pub version: Option<String>,
    pub path: Option<String>,
    pub git: Option<String>,
    pub rev: Option<String>,
    pub max_effects: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub edition: String,
    pub mode: CompileMode,
    pub target: Option<String>,
    pub entry: Option<String>,
    pub effect_ceiling: Vec<String>,
    pub workspace_members: Vec<String>,
    pub registry: Option<String>,
    pub dependencies: BTreeMap<String, DepSpec>,
    pub dev_dependencies: BTreeMap<String, DepSpec>,
    pub features: BTreeMap<String, Vec<String>>,
    pub dep_effects: BTreeMap<String, Vec<String>>,
    pub profile_release_opt: Option<String>,
    pub target_libs: BTreeMap<String, Vec<String>>,
    pub manifest_dir: PathBuf,
    pub manifest_path: PathBuf,
}

fn clean_path(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p.to_path_buf()
    }
}

impl Manifest {
    pub fn is_workspace_root(&self) -> bool {
        !self.workspace_members.is_empty()
    }

    pub fn entry_file(&self) -> PathBuf {
        if let Some(ref e) = self.entry {
            return self.manifest_dir.join(e);
        }
        let main_cand = self.manifest_dir.join("src").join("main.fef9");
        if main_cand.exists() {
            return main_cand;
        }
        let lib_cand = self.manifest_dir.join("src").join("lib.fef9");
        if lib_cand.exists() {
            return lib_cand;
        }
        self.manifest_dir.join("main.fef9")
    }

    pub fn parse_file(path: &Path) -> Result<Self, PkgError> {
        let canonical = fs::canonicalize(path)
            .map(|p| clean_path(&p))
            .unwrap_or_else(|_| path.to_path_buf());
        let text = fs::read_to_string(&canonical).map_err(|e| {
            PkgError::new("E1005", "pkg", format!("Failed to read `{}`: {}", canonical.display(), e))
        })?;
        let dir = canonical.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
        Self::parse_str(&text, &canonical, &dir)
    }

    pub fn parse_str(text: &str, path: &Path, dir: &Path) -> Result<Self, PkgError> {
        let mut m = Self {
            name: String::new(),
            version: "0.1.0".into(),
            edition: "2026".into(),
            mode: CompileMode::Managed,
            target: None,
            entry: None,
            effect_ceiling: Vec::new(),
            workspace_members: Vec::new(),
            registry: None,
            dependencies: BTreeMap::new(),
            dev_dependencies: BTreeMap::new(),
            features: BTreeMap::new(),
            dep_effects: BTreeMap::new(),
            profile_release_opt: None,
            target_libs: BTreeMap::new(),
            manifest_dir: dir.to_path_buf(),
            manifest_path: path.to_path_buf(),
        };

        let mut section = String::new();
        for raw_line in text.lines() {
            let line = strip_toml_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim().to_string();
                continue;
            }
            let Some((k_raw, v_raw)) = line.split_once('=') else {
                continue;
            };
            let k = k_raw.trim().trim_matches('"');
            let v = v_raw.trim();

            match section.as_str() {
                "package" => match k {
                    "name" => m.name = unquote(v),
                    "version" => m.version = unquote(v),
                    "edition" => m.edition = unquote(v),
                    "mode" => {
                        m.mode = if unquote(v) == "bare" {
                            CompileMode::Bare
                        } else {
                            CompileMode::Managed
                        };
                    }
                    "target" => m.target = Some(unquote(v)),
                    "entry" => m.entry = Some(unquote(v)),
                    "effect_ceiling" => m.effect_ceiling = parse_str_array(v),
                    _ => {}
                },
                "workspace" => match k {
                    "members" => m.workspace_members = parse_str_array(v),
                    "registry" => m.registry = Some(unquote(v)),
                    _ => {}
                },
                "dependencies" => {
                    m.dependencies.insert(k.to_string(), parse_dep_spec(v));
                }
                "dev-dependencies" => {
                    m.dev_dependencies.insert(k.to_string(), parse_dep_spec(v));
                }
                "features" => {
                    m.features.insert(k.to_string(), parse_str_array(v));
                }
                "effects" => {
                    if k == "effect_ceiling" || k == "ceiling" {
                        m.effect_ceiling = parse_str_array(v);
                    } else {
                        m.dep_effects.insert(k.to_string(), parse_str_array(v));
                    }
                }
                "profile.release" => {
                    if k == "opt_level" || k == "opt-level" {
                        m.profile_release_opt = Some(unquote(v));
                    }
                }
                other => {
                    if let Some(triple) = other.strip_prefix("target.") {
                        if k == "libs" {
                            m.target_libs.insert(triple.trim_matches('"').to_string(), parse_str_array(v));
                        }
                    }
                }
            }
        }
        Ok(m)
    }

    pub fn effective_dep_effects(&self, dep_name: &str) -> Option<Vec<String>> {
        if let Some(effs) = self.dep_effects.get(dep_name) {
            return Some(effs.clone());
        }
        if let Some(spec) = self.dependencies.get(dep_name) {
            if !spec.max_effects.is_empty() {
                return Some(spec.max_effects.clone());
            }
        }
        None
    }

    pub fn to_toml_string(&self) -> String {
        let mut out = String::new();
        if !self.name.is_empty() {
            out.push_str("[package]\n");
            out.push_str(&format!("name = \"{}\"\n", self.name));
            out.push_str(&format!("version = \"{}\"\n", self.version));
            out.push_str(&format!("edition = \"{}\"\n", self.edition));
            out.push_str(&format!(
                "mode = \"{}\"\n",
                if self.mode == CompileMode::Bare { "bare" } else { "managed" }
            ));
            if let Some(ref t) = self.target {
                out.push_str(&format!("target = \"{}\"\n", t));
            }
            if let Some(ref e) = self.entry {
                out.push_str(&format!("entry = \"{}\"\n", e));
            }
            if !self.effect_ceiling.is_empty() {
                out.push_str(&format!("effect_ceiling = {}\n", format_str_array(&self.effect_ceiling)));
            }
            out.push('\n');
        }
        if !self.workspace_members.is_empty() || self.registry.is_some() {
            out.push_str("[workspace]\n");
            if !self.workspace_members.is_empty() {
                out.push_str(&format!("members = {}\n", format_str_array(&self.workspace_members)));
            }
            if let Some(ref reg) = self.registry {
                out.push_str(&format!("registry = \"{}\"\n", reg));
            }
            out.push('\n');
        }
        if !self.dependencies.is_empty() {
            out.push_str("[dependencies]\n");
            for (name, spec) in &self.dependencies {
                out.push_str(&format!("{} = {}\n", name, format_dep_spec(spec)));
            }
            out.push('\n');
        }
        if !self.dev_dependencies.is_empty() {
            out.push_str("[dev-dependencies]\n");
            for (name, spec) in &self.dev_dependencies {
                out.push_str(&format!("{} = {}\n", name, format_dep_spec(spec)));
            }
            out.push('\n');
        }
        if !self.dep_effects.is_empty() {
            out.push_str("[effects]\n");
            for (name, effs) in &self.dep_effects {
                out.push_str(&format!("{} = {}\n", name, format_str_array(effs)));
            }
            out.push('\n');
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedPackage {
    pub name: String,
    pub version: String,
    pub source: String,
    pub root_dir: PathBuf,
    pub entry_file: PathBuf,
    pub max_effects: Option<Vec<String>>,
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedWorkspace {
    pub root_manifest: Manifest,
    pub root_dir: PathBuf,
    pub registry_dir: Option<PathBuf>,
    pub packages: BTreeMap<String, ResolvedPackage>,
    pub dep_entries: HashMap<String, PathBuf>,
    pub dep_ceilings: HashMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PkgLockEntry {
    pub version: String,
    pub source: String,
    pub sha256: String,
    pub files: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PkgLockfile {
    pub schema_version: String,
    pub compiler: String,
    pub packages: BTreeMap<String, PkgLockEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RegistryIndex {
    name: String,
    versions: Vec<RegistryVersion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RegistryVersion {
    version: String,
    sha256: String,
    #[serde(default)]
    dependencies: BTreeMap<String, String>,
}

pub fn find_workspace_root(start_dir: &Path) -> Option<(PathBuf, Manifest)> {
    let mut cur = start_dir.to_path_buf();
    for _ in 0..5 {
        let cand = cur.join("fef9.toml");
        if cand.exists() {
            if let Ok(m) = Manifest::parse_file(&cand) {
                if m.is_workspace_root() || m.registry.is_some() {
                    return Some((cur, m));
                }
            }
        }
        if !cur.pop() {
            break;
        }
    }
    None
}

pub fn resolve_graph(manifest_path: &Path) -> Result<ResolvedWorkspace, PkgError> {
    let root_manifest = Manifest::parse_file(manifest_path)?;
    let root_dir = root_manifest.manifest_dir.clone();

    // Check enclosing workspace root for shared registry / vendor configuration.
    let ws_meta = if root_manifest.registry.is_some() {
        Some((root_dir.clone(), root_manifest.clone()))
    } else {
        find_workspace_root(&root_dir)
    };
    let registry_dir = root_manifest
        .registry
        .as_ref()
        .map(|r| root_dir.join(r))
        .or_else(|| ws_meta.as_ref().and_then(|(wd, wm)| wm.registry.as_ref().map(|r| wd.join(r))));
    let vendor_dir = {
        let local_v = root_dir.join("vendor");
        if local_v.exists() {
            Some(local_v)
        } else {
            ws_meta
                .as_ref()
                .map(|(wd, _)| wd.join("vendor"))
                .filter(|p| p.exists())
        }
    };
    let cache_dir = ws_meta
        .as_ref()
        .map(|(wd, _)| wd.join(".fef9_cache"))
        .unwrap_or_else(|| root_dir.join(".fef9_cache"));

    // Resolve all direct dependencies (path, git, vendor, registry).
    let mut packages: BTreeMap<String, ResolvedPackage> = BTreeMap::new();
    let mut dep_entries: HashMap<String, PathBuf> = HashMap::new();
    let mut dep_ceilings: HashMap<String, Vec<String>> = HashMap::new();
    let mut constraints: BTreeMap<String, Vec<(String, VersionReq)>> = BTreeMap::new();
    let mut fixed_pkgs: HashSet<String> = HashSet::new();

    if !root_manifest.name.is_empty() {
        packages.insert(
            root_manifest.name.clone(),
            ResolvedPackage {
                name: root_manifest.name.clone(),
                version: root_manifest.version.clone(),
                source: "workspace".into(),
                root_dir: root_dir.clone(),
                entry_file: root_manifest.entry_file(),
                max_effects: None,
                dependencies: root_manifest.dependencies.keys().cloned().collect(),
            },
        );
    }

    let mut queue: Vec<(String, DepSpec, PathBuf, String)> = Vec::new();
    for (dname, dspec) in &root_manifest.dependencies {
        if let Some(effs) = root_manifest.effective_dep_effects(dname) {
            dep_ceilings.insert(dname.clone(), effs);
        }
        queue.push((
            dname.clone(),
            dspec.clone(),
            root_dir.clone(),
            if root_manifest.name.is_empty() { "root".into() } else { root_manifest.name.clone() },
        ));
    }

    let mut visited_manifests: HashSet<PathBuf> = HashSet::new();
    while let Some((dname, dspec, base_dir, requester)) = queue.pop() {
        if let Some(ref p_rel) = dspec.path {
            let pkg_dir = base_dir.join(p_rel);
            let pkg_dir = fs::canonicalize(&pkg_dir).unwrap_or(pkg_dir);
            let dm_path = pkg_dir.join("fef9.toml");
            let dm = Manifest::parse_file(&dm_path).map_err(|_| {
                PkgError::new(
                    "E1005",
                    "pkg",
                    format!("Missing path dependency `{}` at `{}`", dname, dm_path.display()),
                )
            })?;
            let entry = dm.entry_file();
            if visited_manifests.insert(dm.manifest_path.clone()) {
                for (sub_n, sub_s) in &dm.dependencies {
                    queue.push((sub_n.clone(), sub_s.clone(), pkg_dir.clone(), dname.clone()));
                }
            }
            fixed_pkgs.insert(dname.clone());
            dep_entries.insert(dname.clone(), entry.clone());
            packages.insert(
                dname.clone(),
                ResolvedPackage {
                    name: dname.clone(),
                    version: dm.version.clone(),
                    source: format!("path:{}", p_rel),
                    root_dir: pkg_dir,
                    entry_file: entry,
                    max_effects: dep_ceilings.get(&dname).cloned(),
                    dependencies: dm.dependencies.keys().cloned().collect(),
                },
            );
            continue;
        }

        if let Some(ref git_url) = dspec.git {
            let rev = dspec.rev.clone().unwrap_or_else(|| "HEAD".into());
            let checkout = fetch_git_dep(&dname, git_url, &rev, &cache_dir)?;
            let dm_path = checkout.join("fef9.toml");
            let dm = Manifest::parse_file(&dm_path)?;
            let entry = dm.entry_file();
            if visited_manifests.insert(dm.manifest_path.clone()) {
                for (sub_n, sub_s) in &dm.dependencies {
                    queue.push((sub_n.clone(), sub_s.clone(), checkout.clone(), dname.clone()));
                }
            }
            fixed_pkgs.insert(dname.clone());
            dep_entries.insert(dname.clone(), entry.clone());
            packages.insert(
                dname.clone(),
                ResolvedPackage {
                    name: dname.clone(),
                    version: dm.version.clone(),
                    source: format!("git:{}#{}", git_url, rev),
                    root_dir: checkout,
                    entry_file: entry,
                    max_effects: dep_ceilings.get(&dname).cloned(),
                    dependencies: dm.dependencies.keys().cloned().collect(),
                },
            );
            continue;
        }

        // Vendor cache shortcut for versioned deps when vendored locally
        if let Some(ref vd) = vendor_dir {
            let vpkg = vd.join(&dname);
            let vm = vpkg.join("fef9.toml");
            if vm.exists() {
                let dm = Manifest::parse_file(&vm)?;
                if let Some(ref ver_req_s) = dspec.version {
                    let req = VersionReq::parse(ver_req_s)
                        .map_err(|e| PkgError::new("E1004", "pkg", e))?;
                    let v = SemVer::parse(&dm.version)
                        .map_err(|e| PkgError::new("E1004", "pkg", e))?;
                    if !req.matches(&v) {
                        return Err(PkgError::new(
                            "E1004",
                            "pkg",
                            format!("Vendored `{}` v{} does not satisfy `{}` required by `{}`", dname, dm.version, ver_req_s, requester),
                        ));
                    }
                }
                let entry = dm.entry_file();
                fixed_pkgs.insert(dname.clone());
                dep_entries.insert(dname.clone(), entry.clone());
                packages.insert(
                    dname.clone(),
                    ResolvedPackage {
                        name: dname.clone(),
                        version: dm.version.clone(),
                        source: "vendor".into(),
                        root_dir: vpkg,
                        entry_file: entry,
                        max_effects: dep_ceilings.get(&dname).cloned(),
                        dependencies: dm.dependencies.keys().cloned().collect(),
                    },
                );
                continue;
            }
        }

        // Registry dependency: collect constraint for backtracking semver solver
        let req_str = dspec.version.clone().unwrap_or_else(|| "*".into());
        let req = VersionReq::parse(&req_str).map_err(|e| PkgError::new("E1004", "pkg", e))?;
        constraints.entry(dname.clone()).or_default().push((requester, req));
    }

    // Solve all registry constraints with backtracking (highest compatible version wins).
    if !constraints.is_empty() {
        let Some(ref reg_dir) = registry_dir else {
            let names: Vec<String> = constraints.keys().cloned().collect();
            return Err(PkgError::new(
                "E1005",
                "pkg",
                format!("No registry configured for versioned dependency(s): {}", names.join(", ")),
            ));
        };
        let mut chosen: BTreeMap<String, SemVer> = BTreeMap::new();
        let mut active_constraints = constraints.clone();
        solve_semver_backtrack(reg_dir, &mut active_constraints, &mut chosen, &fixed_pkgs)?;

        for (pkg_name, ver) in chosen {
            let pkg_dir = reg_dir.join(&pkg_name).join(ver.to_string());
            let dm_path = pkg_dir.join("fef9.toml");
            let dm = Manifest::parse_file(&dm_path)?;
            let entry = dm.entry_file();
            dep_entries.insert(pkg_name.clone(), entry.clone());
            packages.insert(
                pkg_name.clone(),
                ResolvedPackage {
                    name: pkg_name.clone(),
                    version: ver.to_string(),
                    source: format!("registry:{}", ver),
                    root_dir: pkg_dir,
                    entry_file: entry,
                    max_effects: dep_ceilings.get(&pkg_name).cloned(),
                    dependencies: dm.dependencies.keys().cloned().collect(),
                },
            );
        }
    }

    Ok(ResolvedWorkspace {
        root_manifest,
        root_dir,
        registry_dir,
        packages,
        dep_entries,
        dep_ceilings,
    })
}

fn read_registry_versions(reg_dir: &Path, pkg_name: &str) -> Result<Vec<RegistryVersion>, PkgError> {
    let idx_path = reg_dir.join("index").join(format!("{}.json", pkg_name));
    if idx_path.exists() {
        let txt = fs::read_to_string(&idx_path).map_err(|e| {
            PkgError::new("E1005", "pkg", format!("Failed reading registry index `{}`: {}", idx_path.display(), e))
        })?;
        let idx: RegistryIndex = serde_json::from_str(&txt).map_err(|e| {
            PkgError::new("E1005", "pkg", format!("Invalid registry index JSON `{}`: {}", idx_path.display(), e))
        })?;
        let mut vers = idx.versions;
        vers.sort_by(|a, b| {
            let va = SemVer::parse(&a.version).unwrap_or(SemVer { major: 0, minor: 0, patch: 0 });
            let vb = SemVer::parse(&b.version).unwrap_or(SemVer { major: 0, minor: 0, patch: 0 });
            vb.cmp(&va)
        });
        return Ok(vers);
    }
    Err(PkgError::new(
        "E1005",
        "pkg",
        format!("Package `{}` not found in registry `{}`", pkg_name, reg_dir.display()),
    ))
}

fn solve_semver_backtrack(
    reg_dir: &Path,
    constraints: &mut BTreeMap<String, Vec<(String, VersionReq)>>,
    chosen: &mut BTreeMap<String, SemVer>,
    fixed_pkgs: &HashSet<String>,
) -> Result<(), PkgError> {
    let next = constraints
        .keys()
        .find(|k| !chosen.contains_key(*k) && !fixed_pkgs.contains(*k))
        .cloned();
    let Some(pkg_name) = next else {
        return Ok(());
    };

    let reqs = constraints.get(&pkg_name).cloned().unwrap_or_default();
    let candidates = read_registry_versions(reg_dir, &pkg_name)?;
    let mut matching: Vec<(SemVer, RegistryVersion)> = Vec::new();
    for rv in candidates {
        let sv = SemVer::parse(&rv.version).map_err(|e| PkgError::new("E1004", "pkg", e))?;
        if reqs.iter().all(|(_, r)| r.matches(&sv)) {
            matching.push((sv, rv));
        }
    }

    if matching.is_empty() {
        let desc: Vec<String> = reqs
            .iter()
            .map(|(who, r)| format!("`{}` requires `{}`", who, r.raw))
            .collect();
        return Err(PkgError::new(
            "E1004",
            "pkg",
            format!("SemVer conflict for `{}`: {}", pkg_name, desc.join(", ")),
        ));
    }

    let mut last_err = None;
    for (sv, rv) in matching {
        let saved_constraints = constraints.clone();
        chosen.insert(pkg_name.clone(), sv);
        let mut ok = true;
        for (dep_n, dep_req_s) in &rv.dependencies {
            let req = VersionReq::parse(dep_req_s).map_err(|e| PkgError::new("E1004", "pkg", e))?;
            if let Some(existing_v) = chosen.get(dep_n) {
                if !req.matches(existing_v) {
                    last_err = Some(PkgError::new(
                        "E1004",
                        "pkg",
                        format!(
                            "SemVer conflict for `{}`: `{}` v{} requires `{}`, but v{} is selected",
                            dep_n, pkg_name, sv, dep_req_s, existing_v
                        ),
                    ));
                    ok = false;
                    break;
                }
            }
            constraints
                .entry(dep_n.clone())
                .or_default()
                .push((format!("{}@{}", pkg_name, sv), req));
        }
        if ok {
            match solve_semver_backtrack(reg_dir, constraints, chosen, fixed_pkgs) {
                Ok(()) => return Ok(()),
                Err(e) => last_err = Some(e),
            }
        }
        chosen.remove(&pkg_name);
        *constraints = saved_constraints;
    }

    Err(last_err.unwrap_or_else(|| {
        PkgError::new("E1004", "pkg", format!("Unable to resolve version for `{}`", pkg_name))
    }))
}

fn fetch_git_dep(name: &str, git_url: &str, rev: &str, cache_dir: &Path) -> Result<PathBuf, PkgError> {
    let git_root = cache_dir.join("git");
    fs::create_dir_all(&git_root).map_err(|e| {
        PkgError::new("E1005", "pkg", format!("Failed creating git cache dir: {}", e))
    })?;
    let safe_rev: String = rev.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let dest = clean_path(&git_root.join(format!("{}-{}", name, safe_rev)));
    if dest.join("fef9.toml").exists() {
        return Ok(dest);
    }
    if dest.exists() {
        let _ = fs::remove_dir_all(&dest);
    }
    let clone = Command::new("git")
        .args(["clone", "--quiet", git_url])
        .arg(&dest)
        .output()
        .map_err(|e| PkgError::new("E1005", "pkg", format!("Failed to invoke git: {}", e)))?;
    if !clone.status.success() {
        return Err(PkgError::new(
            "E1005",
            "pkg",
            format!("git clone failed for `{}`: {}", git_url, String::from_utf8_lossy(&clone.stderr)),
        ));
    }
    if rev != "HEAD" {
        let co = Command::new("git")
            .arg("-C")
            .arg(&dest)
            .args(["checkout", "--quiet", rev])
            .output()
            .map_err(|e| PkgError::new("E1005", "pkg", format!("Failed git checkout: {}", e)))?;
        if !co.status.success() {
            return Err(PkgError::new(
                "E1005",
                "pkg",
                format!("git checkout `{}` failed: {}", rev, String::from_utf8_lossy(&co.stderr)),
            ));
        }
    }
    Ok(dest)
}

fn hash_package_dir(dir: &Path) -> Result<(String, BTreeMap<String, String>), PkgError> {
    let mut files = BTreeMap::new();
    collect_hash_files(dir, dir, &mut files)?;
    let mut combined = String::new();
    for (rel, digest) in &files {
        combined.push_str(rel);
        combined.push(':');
        combined.push_str(digest);
        combined.push('\n');
    }
    let pkg_sha = sha256_hex(combined.as_bytes());
    Ok((pkg_sha, files))
}

fn collect_hash_files(root: &Path, cur: &Path, out: &mut BTreeMap<String, String>) -> Result<(), PkgError> {
    let entries = fs::read_dir(cur).map_err(|e| {
        PkgError::new("E1005", "pkg", format!("Failed reading `{}`: {}", cur.display(), e))
    })?;
    for ent in entries.flatten() {
        let p = ent.path();
        let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if fname == "target" || fname == "vendor" || fname == ".git" || fname == ".fef9_cache" || fname == "fef9.lock.json" {
            continue;
        }
        if p.is_dir() {
            collect_hash_files(root, &p, out)?;
        } else if fname == "fef9.toml" || p.extension().and_then(|s| s.to_str()) == Some("fef9") {
            let bytes = fs::read(&p).map_err(|e| {
                PkgError::new("E1005", "pkg", format!("Failed reading `{}`: {}", p.display(), e))
            })?;
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            out.insert(rel, sha256_hex(&bytes));
        }
    }
    Ok(())
}

pub fn generate_lockfile(ws: &ResolvedWorkspace) -> Result<PkgLockfile, PkgError> {
    let mut pkgs = BTreeMap::new();
    for (name, pkg) in &ws.packages {
        let (sha, files) = hash_package_dir(&pkg.root_dir)?;
        pkgs.insert(
            name.clone(),
            PkgLockEntry {
                version: pkg.version.clone(),
                source: pkg.source.clone(),
                sha256: sha,
                files,
            },
        );
    }
    Ok(PkgLockfile {
        schema_version: "2.0".into(),
        compiler: format!("fef9c {}", env!("CARGO_PKG_VERSION")),
        packages: pkgs,
    })
}

pub fn verify_lockfile(lock_path: &Path, ws: &ResolvedWorkspace) -> Vec<PkgError> {
    let mut errs = Vec::new();
    let txt = match fs::read_to_string(lock_path) {
        Ok(t) => t,
        Err(e) => {
            errs.push(PkgError::new(
                "E1003",
                "lockfile",
                format!("Missing or unreadable lockfile `{}`: {}", lock_path.display(), e),
            ));
            return errs;
        }
    };
    let lf: PkgLockfile = match serde_json::from_str(&txt) {
        Ok(l) => l,
        Err(e) => {
            errs.push(PkgError::new("E1003", "lockfile", format!("Invalid lockfile JSON: {}", e)));
            return errs;
        }
    };
    for (name, pkg) in &ws.packages {
        let Some(entry) = lf.packages.get(name) else {
            errs.push(PkgError::new(
                "E1003",
                "lockfile",
                format!("Package `{}` is missing from fef9.lock.json", name),
            ));
            continue;
        };
        if entry.version != pkg.version {
            errs.push(PkgError::new(
                "E1003",
                "lockfile",
                format!(
                    "Package `{}` version mismatch: lockfile={}, resolved={}",
                    name, entry.version, pkg.version
                ),
            ));
        }
        match hash_package_dir(&pkg.root_dir) {
            Ok((actual_sha, actual_files)) => {
                if actual_sha != entry.sha256 {
                    let mut detail = String::new();
                    for (rel, exp_h) in &entry.files {
                        if actual_files.get(rel) != Some(exp_h) {
                            detail = format!(" (file `{}` modified or missing)", rel);
                            break;
                        }
                    }
                    errs.push(PkgError::new(
                        "E1003",
                        "lockfile",
                        format!(
                            "SHA-256 mismatch for package `{}`{}: expected {}, got {}",
                            name, detail, entry.sha256, actual_sha
                        ),
                    ));
                }
            }
            Err(e) => errs.push(PkgError::new("E1003", "lockfile", e.message)),
        }
    }
    errs
}

pub fn lockfile_path_for(ws: &ResolvedWorkspace) -> PathBuf {
    let local = ws.root_dir.join("fef9.lock.json");
    if local.exists() {
        return local;
    }
    if let Some((wd, _)) = find_workspace_root(&ws.root_dir) {
        let wl = wd.join("fef9.lock.json");
        if wl.exists() {
            return wl;
        }
    }
    local
}

pub fn cmd_init(dir: &Path, is_lib: bool) -> Result<(), PkgError> {
    fs::create_dir_all(dir.join("src")).map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
    let pkg_name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("fef9_app")
        .replace('-', "_");
    let manifest_path = dir.join("fef9.toml");
    if !manifest_path.exists() {
        let toml = format!(
            "[package]\nname = \"{}\"\nversion = \"0.1.0\"\nedition = \"2026\"\nmode = \"managed\"\n\n[dependencies]\n",
            pkg_name
        );
        fs::write(&manifest_path, toml).map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
    }
    if is_lib {
        let lib_path = dir.join("src").join("lib.fef9");
        if !lib_path.exists() {
            fs::write(
                lib_path,
                format!("module {}\n\npub fn add(a: i64, b: i64) -> i64\n    effects [no_alloc]\n{{\n    return a + b\n}}\n", pkg_name),
            )
            .map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
        }
    } else {
        let main_path = dir.join("src").join("main.fef9");
        if !main_path.exists() {
            fs::write(
                main_path,
                format!("module {}\n\npub fn main() -> i32\n    effects [io]\n{{\n    println_str(\"Hello from {}\")\n    return 0\n}}\n", pkg_name, pkg_name),
            )
            .map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
        }
    }
    Ok(())
}

pub fn cmd_new(parent: &Path, name: &str, is_lib: bool) -> Result<PathBuf, PkgError> {
    let dir = parent.join(name);
    cmd_init(&dir, is_lib)?;
    Ok(dir)
}

pub fn cmd_add(manifest_path: &Path, name: &str, spec: DepSpec) -> Result<(), PkgError> {
    let mut m = Manifest::parse_file(manifest_path)?;
    m.dependencies.insert(name.to_string(), spec);
    fs::write(manifest_path, m.to_toml_string()).map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))
}

pub fn cmd_remove(manifest_path: &Path, name: &str) -> Result<(), PkgError> {
    let mut m = Manifest::parse_file(manifest_path)?;
    m.dependencies.remove(name);
    m.dep_effects.remove(name);
    fs::write(manifest_path, m.to_toml_string()).map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))
}

pub fn cmd_update(manifest_path: &Path) -> Result<PkgLockfile, PkgError> {
    let ws = resolve_graph(manifest_path)?;
    let lf = generate_lockfile(&ws)?;
    let lock_path = ws.root_dir.join("fef9.lock.json");
    let json = serde_json::to_string_pretty(&lf).map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
    fs::write(&lock_path, json).map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
    Ok(lf)
}

pub fn cmd_fetch(manifest_path: &Path) -> Result<ResolvedWorkspace, PkgError> {
    resolve_graph(manifest_path)
}

pub fn cmd_vendor(manifest_path: &Path, vendor_dir: &Path) -> Result<usize, PkgError> {
    let ws = resolve_graph(manifest_path)?;
    fs::create_dir_all(vendor_dir).map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
    let mut manifest_map = BTreeMap::new();
    let mut count = 0usize;
    for (name, pkg) in &ws.packages {
        if pkg.source == "workspace" {
            continue;
        }
        let dest = vendor_dir.join(name);
        if dest.exists() {
            let _ = fs::remove_dir_all(&dest);
        }
        copy_dir_filtered(&pkg.root_dir, &dest)?;
        manifest_map.insert(name.clone(), pkg.version.clone());
        count += 1;
    }
    let meta = json!({ "schema_version": "1.0", "vendored": manifest_map });
    fs::write(
        vendor_dir.join("manifest.json"),
        serde_json::to_string_pretty(&meta).unwrap_or_default(),
    )
    .map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
    Ok(count)
}

pub fn cmd_doc(manifest_path: &Path) -> Result<PathBuf, PkgError> {
    let ws = resolve_graph(manifest_path)?;
    let doc_dir = ws.root_dir.join("target").join("doc");
    fs::create_dir_all(&doc_dir).map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
    let mut index = String::from("# FEF9 Package Documentation\n\n");
    for (name, pkg) in &ws.packages {
        let src = fs::read_to_string(&pkg.entry_file).unwrap_or_default();
        let (prog, _) = parse_source(&src);
        let mut md = format!("# `{}` v{}\n\nSource: `{}`\n\n", name, pkg.version, pkg.entry_file.display());
        if !prog.structs.is_empty() {
            md.push_str("## Structs\n\n");
            for s in &prog.structs {
                if s.is_pub {
                    md.push_str(&format!("- `pub struct {}`\n", s.name));
                }
            }
            md.push('\n');
        }
        if !prog.enums.is_empty() {
            md.push_str("## Enums\n\n");
            for e in &prog.enums {
                if e.is_pub {
                    md.push_str(&format!("- `pub enum {}`\n", e.name));
                }
            }
            md.push('\n');
        }
        md.push_str("## Public Functions\n\n");
        let lines: Vec<&str> = src.lines().collect();
        for f in prog.all_functions() {
            if !f.is_pub {
                continue;
            }
            let ps: Vec<String> = f.params.iter().map(|(n, t)| format!("{}: {}", n, t.to_fef9())).collect();
            let ret = if f.ret_type == TypeExpr::Void {
                String::new()
            } else {
                format!(" -> {}", f.ret_type.to_fef9())
            };
            let eff = if f.effects.is_empty() {
                String::new()
            } else {
                format!(" effects [{}]", f.effects.join(", "))
            };
            md.push_str(&format!("### `pub fn {}({}){}{}`\n\n", f.name, ps.join(", "), ret, eff));
            let short = f.name.split("__").last().unwrap_or(&f.name);
            let pat = format!("fn {}", short);
            if let Some(idx) = lines.iter().position(|l| l.contains(&pat)) {
                let mut docs = Vec::new();
                let mut i = idx;
                while i > 0 {
                    i -= 1;
                    let t = lines[i].trim();
                    if let Some(d) = t.strip_prefix("///") {
                        docs.push(d.trim().to_string());
                    } else {
                        break;
                    }
                }
                docs.reverse();
                if !docs.is_empty() {
                    md.push_str(&format!("{}\n\n", docs.join("\n")));
                }
            }
        }
        fs::write(doc_dir.join(format!("{}.md", name)), md)
            .map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
        index.push_str(&format!("- [{}]({}.md) (v{})\n", name, name, pkg.version));
    }
    fs::write(doc_dir.join("index.md"), index).map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
    Ok(doc_dir)
}

pub fn cmd_publish(manifest_path: &Path, registry_dir: &Path) -> Result<String, PkgError> {
    let m = Manifest::parse_file(manifest_path)?;
    if m.name.is_empty() {
        return Err(PkgError::new("E1005", "pkg", "Missing [package].name for publish"));
    }
    let _ = SemVer::parse(&m.version).map_err(|e| PkgError::new("E1004", "pkg", e))?;
    let dest = registry_dir.join(&m.name).join(&m.version);
    if dest.exists() {
        let _ = fs::remove_dir_all(&dest);
    }
    copy_dir_filtered(&m.manifest_dir, &dest)?;
    let (pkg_sha, _) = hash_package_dir(&dest)?;
    let mut deps_map = BTreeMap::new();
    for (dn, ds) in &m.dependencies {
        if let Some(ref v) = ds.version {
            deps_map.insert(dn.clone(), v.clone());
        }
    }
    let idx_dir = registry_dir.join("index");
    fs::create_dir_all(&idx_dir).map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
    let idx_path = idx_dir.join(format!("{}.json", m.name));
    let mut idx = if idx_path.exists() {
        let txt = fs::read_to_string(&idx_path).unwrap_or_default();
        serde_json::from_str::<RegistryIndex>(&txt).unwrap_or(RegistryIndex {
            name: m.name.clone(),
            versions: vec![],
        })
    } else {
        RegistryIndex {
            name: m.name.clone(),
            versions: vec![],
        }
    };
    idx.versions.retain(|v| v.version != m.version);
    idx.versions.push(RegistryVersion {
        version: m.version.clone(),
        sha256: pkg_sha.clone(),
        dependencies: deps_map,
    });
    fs::write(
        &idx_path,
        serde_json::to_string_pretty(&idx).unwrap_or_default(),
    )
    .map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
    Ok(pkg_sha)
}

pub fn check_package(
    manifest_path: &Path,
    locked: bool,
    ceiling_override: Option<&[String]>,
) -> Result<(Program, ResolvedWorkspace), Vec<Value>> {
    let ws = resolve_graph(manifest_path).map_err(|e| vec![e.to_json()])?;
    let mut errors = Vec::new();
    if locked {
        let lp = lockfile_path_for(&ws);
        for e in verify_lockfile(&lp, &ws) {
            errors.push(e.to_json());
        }
        if !errors.is_empty() {
            return Err(errors);
        }
    }

    let entry = ws.root_manifest.entry_file();
    let raw_src = fs::read_to_string(&entry).unwrap_or_default();
    let (prog, parse_diags) = match load_program_graph_with_deps(&entry, &ws.dep_entries) {
        Ok(r) => r,
        Err(e) => {
            return Err(vec![json!({
                "code": "E1005", "severity": "error", "stage": "modules", "message": e
            })]);
        }
    };
    for d in parse_diags {
        if d.severity == "error" {
            errors.push(serde_json::to_value(d).unwrap());
        }
    }
    let concrete = match monomorphize_program(&prog) {
        Ok(cp) => cp,
        Err(merrs) => {
            for me in merrs {
                errors.push(serde_json::to_value(me).unwrap());
            }
            return Err(errors);
        }
    };
    for e in TypeChecker::new().check_program(&concrete) {
        errors.push(serde_json::to_value(e).unwrap());
    }
    let ceiling_owned: Vec<String> = if let Some(ov) = ceiling_override {
        ov.to_vec()
    } else {
        ws.root_manifest.effect_ceiling.clone()
    };
    let ceiling_refs: Vec<&str> = ceiling_owned.iter().map(String::as_str).collect();
    let ec = EffectChecker::new(ws.root_manifest.mode, &ceiling_refs)
        .with_dep_ceilings(ws.dep_ceilings.clone());
    for e in ec.check_program(&concrete) {
        errors.push(serde_json::to_value(e).unwrap());
    }
    let mut bc = BorrowChecker::new();
    bc.check_no_manual_lifetimes(&raw_src);
    bc.check_program(&concrete);
    for e in bc.finish() {
        errors.push(serde_json::to_value(e).unwrap());
    }
    for e in audit_program(&concrete) {
        errors.push(serde_json::to_value(e).unwrap());
    }

    if errors.is_empty() {
        Ok((concrete, ws))
    } else {
        Err(errors)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_package(
    manifest_path: &Path,
    target_override: Option<&str>,
    release: bool,
    debug_info: bool,
    check_ub: bool,
    locked: bool,
    gui: bool,
    out_override: Option<&Path>,
) -> Result<PathBuf, Vec<Value>> {
    let (prog, ws) = check_package(manifest_path, locked, None)?;
    let target = target_override
        .or(ws.root_manifest.target.as_deref())
        .unwrap_or(if ws.root_manifest.mode == CompileMode::Bare {
            "aarch64-unknown-none"
        } else {
            "x86_64-pc-windows-msvc"
        });
    let out_dir = ws.root_dir.join("target").join(if release { "release" } else { "debug" });
    fs::create_dir_all(&out_dir).map_err(|e| vec![json!({ "code": "E0001", "message": e.to_string() })])?;
    let bin_name = if ws.root_manifest.mode == CompileMode::Bare {
        format!("{}.elf", ws.root_manifest.name)
    } else if target.contains("windows") {
        format!("{}.exe", ws.root_manifest.name)
    } else {
        ws.root_manifest.name.clone()
    };
    let output_bin = out_override
        .map(PathBuf::from)
        .unwrap_or_else(|| out_dir.join(bin_name));
    let ir_path = output_bin.with_extension("ll");
    let entry = ws.root_manifest.entry_file();
    let ir = LlvmEmitter::new(target, ws.root_manifest.mode)
        .with_debug(debug_info)
        .with_source_file(&entry)
        .with_ub_checks(check_ub)
        .emit_program_checked(&prog)
        .map_err(|errs| {
            errs.into_iter()
                .map(|m| json!({ "code": "E0099", "severity": "error", "stage": "codegen", "message": m }))
                .collect::<Vec<_>>()
        })?;
    fs::write(&ir_path, &ir).map_err(|e| vec![json!({ "code": "E0001", "message": e.to_string() })])?;
    let extra_libs = ws.root_manifest.target_libs.get(target).cloned().unwrap_or_default();
    build_native(&BuildConfig {
        ir_path,
        output_bin: output_bin.clone(),
        target_triple: target.to_string(),
        mode: ws.root_manifest.mode,
        release,
        linker_script: None,
        raw_bin_out: None,
        extra_libs,
        gui_subsystem: gui,
        debug_info,
    })
    .map_err(|e| vec![json!({ "code": "E0099", "severity": "error", "stage": "link", "message": e })])?;
    Ok(output_bin)
}

pub fn test_package(manifest_path: &Path, check_ub: bool, locked: bool) -> Result<Value, Vec<Value>> {
    let (_prog, ws) = check_package(manifest_path, locked, None)?;
    let entry = ws.root_manifest.entry_file();
    let runner = TestRunner::new(check_ub);
    let rep = runner
        .run_file_tests(&entry)
        .map_err(|e| vec![json!({ "code": "E0099", "severity": "error", "stage": "test", "message": e })])?;
    Ok(serde_json::to_value(rep).unwrap_or_else(|_| json!({ "ok": false })))
}

fn copy_dir_filtered(src: &Path, dst: &Path) -> Result<(), PkgError> {
    fs::create_dir_all(dst).map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
    for ent in fs::read_dir(src).map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?.flatten() {
        let p = ent.path();
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name == "target" || name == "vendor" || name == ".git" || name == ".fef9_cache" || name == "fef9.lock.json" {
            continue;
        }
        let target = dst.join(name);
        if p.is_dir() {
            copy_dir_filtered(&p, &target)?;
        } else {
            fs::copy(&p, &target).map_err(|e| PkgError::new("E1005", "pkg", e.to_string()))?;
        }
    }
    Ok(())
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_str = false;
    for (i, ch) in line.char_indices() {
        if ch == '"' {
            in_str = !in_str;
        } else if ch == '#' && !in_str {
            return &line[..i];
        }
    }
    line
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches('"').to_string()
}

fn parse_str_array(s: &str) -> Vec<String> {
    let inner = s.trim().trim_start_matches('[').trim_end_matches(']');
    inner
        .split(',')
        .map(|x| x.trim().trim_matches('"').to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

fn format_str_array(items: &[String]) -> String {
    let inner: Vec<String> = items.iter().map(|s| format!("\"{}\"", s)).collect();
    format!("[{}]", inner.join(", "))
}

fn parse_dep_spec(raw: &str) -> DepSpec {
    let s = raw.trim();
    if s.starts_with('{') && s.ends_with('}') {
        let inner = &s[1..s.len() - 1];
        let mut spec = DepSpec::default();
        for pair in split_top_level_commas(inner) {
            if let Some((k, v)) = pair.split_once('=') {
                let kt = k.trim();
                let vt = v.trim();
                match kt {
                    "version" => spec.version = Some(unquote(vt)),
                    "path" => spec.path = Some(unquote(vt)),
                    "git" => spec.git = Some(unquote(vt)),
                    "rev" => spec.rev = Some(unquote(vt)),
                    "max_effects" => spec.max_effects = parse_str_array(vt),
                    _ => {}
                }
            }
        }
        spec
    } else {
        DepSpec {
            version: Some(unquote(s)),
            ..DepSpec::default()
        }
    }
}

fn format_dep_spec(spec: &DepSpec) -> String {
    if spec.path.is_none() && spec.git.is_none() && spec.rev.is_none() && spec.max_effects.is_empty() {
        return format!("\"{}\"", spec.version.as_deref().unwrap_or("*"));
    }
    let mut parts = Vec::new();
    if let Some(ref v) = spec.version {
        parts.push(format!("version = \"{}\"", v));
    }
    if let Some(ref p) = spec.path {
        parts.push(format!("path = \"{}\"", p));
    }
    if let Some(ref g) = spec.git {
        parts.push(format!("git = \"{}\"", g));
    }
    if let Some(ref r) = spec.rev {
        parts.push(format!("rev = \"{}\"", r));
    }
    if !spec.max_effects.is_empty() {
        parts.push(format!("max_effects = {}", format_str_array(&spec.max_effects)));
    }
    format!("{{ {} }}", parts.join(", "))
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut depth = 0i32;
    let mut in_str = false;
    for (i, ch) in s.char_indices() {
        if ch == '"' {
            in_str = !in_str;
        } else if !in_str {
            if ch == '[' || ch == '{' {
                depth += 1;
            } else if ch == ']' || ch == '}' {
                depth -= 1;
            } else if ch == ',' && depth == 0 {
                out.push(&s[start..i]);
                start = i + 1;
            }
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}
