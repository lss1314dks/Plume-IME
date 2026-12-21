use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackId {
    Ai,
    Frontend,
    Backend,
    Database,
    Cli,
}

impl PackId {
    pub const ALL: [PackId; 5] = [
        PackId::Ai,
        PackId::Frontend,
        PackId::Backend,
        PackId::Database,
        PackId::Cli,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            PackId::Ai => "ai",
            PackId::Frontend => "frontend",
            PackId::Backend => "backend",
            PackId::Database => "database",
            PackId::Cli => "cli",
        }
    }

    pub const fn bit(self) -> u8 {
        match self {
            PackId::Ai => 1 << 0,
            PackId::Frontend => 1 << 1,
            PackId::Backend => 1 << 2,
            PackId::Database => 1 << 3,
            PackId::Cli => 1 << 4,
        }
    }

    pub const fn meta(self) -> (&'static str, &'static str, &'static str) {
        match self {
            PackId::Ai => ("AI 与大模型", "覆盖大模型、RAG、Agent 与训练推理框架", "DeepSeek · PyTorch · LangChain"),
            PackId::Frontend => ("前端开发", "覆盖主流框架、构建工具、样式与桌面端技术", "Next.js · Tailwind CSS · Vitest"),
            PackId::Backend => ("后端与云原生", "覆盖 Web 框架、网关、消息队列与可观测栈", "FastAPI · gRPC · Kubernetes"),
            PackId::Database => ("数据库与存储", "覆盖关系型、分析型、向量库与 ORM 工具", "PostgreSQL · ClickHouse · Drizzle"),
            PackId::Cli => ("命令行与运维", "覆盖容器编排、构建系统与常用终端工具", "kubectl · Terraform · ripgrep"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackPriority {
    Primary,
    Secondary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackTerm {
    pub pack: PackId,
    pub alias: &'static str,
    pub canonical: &'static str,
    pub priority: PackPriority,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackInfo {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub examples: String,
    pub count: usize,
}

/// All domain packs default to disabled so upgrading preserves existing ranking baselines.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DomainPacks {
    pub ai: bool,
    pub frontend: bool,
    pub backend: bool,
    pub database: bool,
    pub cli: bool,
}

impl DomainPacks {
    pub const fn all() -> Self {
        Self {
            ai: true,
            frontend: true,
            backend: true,
            database: true,
            cli: true,
        }
    }

    pub const fn mask(&self) -> u8 {
        (if self.ai { PackId::Ai.bit() } else { 0 })
            | (if self.frontend { PackId::Frontend.bit() } else { 0 })
            | (if self.backend { PackId::Backend.bit() } else { 0 })
            | (if self.database { PackId::Database.bit() } else { 0 })
            | (if self.cli { PackId::Cli.bit() } else { 0 })
    }

    pub const fn any_enabled(&self) -> bool {
        self.mask() != 0
    }

    pub const fn is_enabled(&self, pack: PackId) -> bool {
        (self.mask() & pack.bit()) != 0
    }
}

struct PackCatalog {
    lists: [Vec<PackTerm>; 5],
    by_alias: HashMap<&'static str, PackTerm>,
    by_initial: HashMap<u8, Vec<PackTerm>>,
}

fn parse_pack(pack: PackId, raw: &'static str) -> Vec<PackTerm> {
    let mut out = Vec::new();
    for line in raw.trim_start_matches('\u{feff}').lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut fields = trimmed.split('\t');
        let (Some(alias), Some(canonical), Some(prio)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if fields.next().is_some() {
            continue;
        }
        let priority = match prio.trim() {
            "primary" => PackPriority::Primary,
            "secondary" => PackPriority::Secondary,
            _ => continue,
        };
        let alias = alias.trim();
        let canonical = canonical.trim();
        if alias.len() < 2
            || !alias.bytes().all(|b| b.is_ascii_lowercase())
            || canonical.is_empty()
        {
            continue;
        }
        out.push(PackTerm {
            pack,
            alias,
            canonical,
            priority,
        });
    }
    out
}

fn catalog() -> &'static PackCatalog {
    static CATALOG: OnceLock<PackCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let lists = [
            parse_pack(PackId::Ai, include_str!("../../../resources/packs/ai.tsv")),
            parse_pack(
                PackId::Frontend,
                include_str!("../../../resources/packs/frontend.tsv"),
            ),
            parse_pack(
                PackId::Backend,
                include_str!("../../../resources/packs/backend.tsv"),
            ),
            parse_pack(
                PackId::Database,
                include_str!("../../../resources/packs/database.tsv"),
            ),
            parse_pack(PackId::Cli, include_str!("../../../resources/packs/cli.tsv")),
        ];
        let mut by_alias = HashMap::new();
        let mut by_initial: HashMap<u8, Vec<PackTerm>> = HashMap::new();
        for list in &lists {
            for &term in list {
                by_alias.entry(term.alias).or_insert(term);
                by_initial
                    .entry(term.alias.as_bytes()[0])
                    .or_default()
                    .push(term);
            }
        }
        for bucket in by_initial.values_mut() {
            bucket.sort_by_key(|t| std::cmp::Reverse(t.alias.len()));
        }
        PackCatalog {
            lists,
            by_alias,
            by_initial,
        }
    })
}

pub fn all_pack_infos() -> Vec<PackInfo> {
    let cat = catalog();
    PackId::ALL
        .iter()
        .enumerate()
        .map(|(i, &pack)| {
            let (name, summary, examples) = pack.meta();
            PackInfo {
                id: pack.as_str().to_owned(),
                name: name.to_owned(),
                summary: summary.to_owned(),
                examples: examples.to_owned(),
                count: cat.lists[i].len(),
            }
        })
        .collect()
}

pub fn lookup_pack_term(packs: DomainPacks, raw_lower: &str) -> Option<&'static PackTerm> {
    if !packs.any_enabled() {
        return None;
    }
    let term = catalog().by_alias.get(raw_lower)?;
    packs.is_enabled(term.pack).then_some(term)
}

pub fn iter_enabled_terms(packs: DomainPacks) -> impl Iterator<Item = &'static PackTerm> {
    let cat = catalog();
    cat.lists
        .iter()
        .flatten()
        .filter(move |t| packs.is_enabled(t.pack))
}

/// Sorted longest-alias-first bucket for prefix matching inside mixed compositions.
pub fn bucket_by_initial(initial: u8) -> &'static [PackTerm] {
    catalog()
        .by_initial
        .get(&initial)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn pack_sources_are_valid_non_empty_and_conflict_free() {
        let sources = [
            (PackId::Ai, include_str!("../../../resources/packs/ai.tsv")),
            (
                PackId::Frontend,
                include_str!("../../../resources/packs/frontend.tsv"),
            ),
            (
                PackId::Backend,
                include_str!("../../../resources/packs/backend.tsv"),
            ),
            (
                PackId::Database,
                include_str!("../../../resources/packs/database.tsv"),
            ),
            (PackId::Cli, include_str!("../../../resources/packs/cli.tsv")),
        ];
        let mut seen = HashSet::new();
        for (pack, raw) in sources {
            let mut non_empty = 0usize;
            for (line_no, line) in raw.trim_start_matches('\u{feff}').lines().enumerate() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                let cols: Vec<&str> = trimmed.split('\t').collect();
                assert_eq!(
                    cols.len(),
                    3,
                    "pack {:?} line {} must have 3 columns: {trimmed}",
                    pack,
                    line_no + 1
                );
                let (alias, canonical, prio) = (cols[0], cols[1], cols[2]);
                assert!(
                    alias.len() >= 2 && alias.bytes().all(|b| b.is_ascii_lowercase()),
                    "invalid alias {alias:?} in {:?}",
                    pack
                );
                assert!(
                    !canonical.is_empty(),
                    "empty canonical for {alias:?} in {:?}",
                    pack
                );
                assert!(
                    matches!(prio, "primary" | "secondary"),
                    "invalid priority {prio:?} for {alias:?} in {:?}",
                    pack
                );
                assert!(
                    seen.insert(alias.to_owned()),
                    "duplicate alias {alias:?} across packs (found in {:?})",
                    pack
                );
                non_empty += 1;
            }
            assert!(non_empty >= 20, "pack {:?} unexpectedly small", pack);
        }
    }

    #[test]
    fn default_packs_are_all_disabled_and_lookup_respects_flags() {
        let off = DomainPacks::default();
        assert_eq!(off.mask(), 0);
        assert!(!off.any_enabled());
        assert_eq!(iter_enabled_terms(off).count(), 0);
        assert!(lookup_pack_term(off, "deepseek").is_none());

        let ai_only = DomainPacks {
            ai: true,
            ..DomainPacks::default()
        };
        assert_eq!(
            lookup_pack_term(ai_only, "deepseek").map(|t| (t.canonical, t.priority)),
            Some(("DeepSeek", PackPriority::Primary))
        );
        assert_eq!(
            lookup_pack_term(ai_only, "rag").map(|t| t.priority),
            Some(PackPriority::Secondary)
        );
        assert!(lookup_pack_term(ai_only, "nextjs").is_none());
        assert!(iter_enabled_terms(ai_only).count() >= 20);
        assert_eq!(all_pack_infos().len(), 5);
    }
}
