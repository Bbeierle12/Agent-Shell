use std::path::Path;

use agent_db::{Collection, Database, Query};
use anyhow::{bail, Context, Result};

use super::models::Repository;

/// Stats summary returned by the `/v1/repos/stats` endpoint.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RepoStoreStats {
    pub total_repos: usize,
    pub live_keys: usize,
    pub data_files: usize,
    pub total_data_bytes: u64,
    pub fragmentation: f64,
}

/// Wrapper around `agent_db::Database` for repository storage.
pub struct RepoStore {
    db: Database,
}

impl RepoStore {
    /// Open (or create) the repo store at the given directory.
    pub fn open(path: &Path) -> Result<Self> {
        let db = Database::open_at(path)
            .map_err(|e| anyhow::anyhow!(e))
            .with_context(|| format!("Failed to open RepoStore at {}", path.display()))?;
        Ok(Self { db })
    }

    // -----------------------------------------------------------------------
    // Collection accessor
    // -----------------------------------------------------------------------

    fn repos(&self) -> Collection<'_, Repository> {
        self.db.collection("repos")
    }

    // -----------------------------------------------------------------------
    // CRUD operations
    // -----------------------------------------------------------------------

    /// List repos, optionally filtered by language, with a limit.
    /// Sorted newest-first by `collected_at`.
    pub fn list(
        &self,
        query_text: Option<&str>,
        language: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Repository>> {
        let all: Vec<(u64, Repository)> = self.repos().list_all()?;
        let records: Vec<Repository> = all
            .into_iter()
            .map(|(id, mut r)| {
                r.id = id;
                r
            })
            .collect();

        let mut q = Query::new();

        if let Some(text) = query_text {
            if !text.is_empty() {
                let needle = text.to_lowercase();
                q = q.filter(move |r: &Repository| {
                    r.owner.to_lowercase().contains(&needle)
                        || r.name.to_lowercase().contains(&needle)
                        || r.url.to_lowercase().contains(&needle)
                        || r.description
                            .as_ref()
                            .map(|d| d.to_lowercase().contains(&needle))
                            .unwrap_or(false)
                });
            }
        }

        if let Some(lang) = language {
            if !lang.is_empty() {
                let lang = lang.to_string();
                q = q.filter(move |r: &Repository| {
                    r.language
                        .as_ref()
                        .map(|l| l.eq_ignore_ascii_case(&lang))
                        .unwrap_or(false)
                });
            }
        }

        q = q.order_by(|a: &Repository, b: &Repository| b.collected_at.cmp(&a.collected_at));
        q = q.limit(limit);

        let results: Vec<Repository> = q.execute(&records).into_iter().cloned().collect();
        Ok(results)
    }

    /// Get a single repo by ID.
    pub fn get(&self, id: u64) -> Result<Option<Repository>> {
        let repo = self.repos().get(id)?;
        Ok(repo.map(|mut r| {
            r.id = id;
            r
        }))
    }

    /// Insert a new repository. Returns the new ID.
    /// Enforces URL uniqueness.
    pub fn add(&self, repo: &Repository) -> Result<u64> {
        // Check URL uniqueness
        let existing = self.repos().list_all()?;
        if existing.iter().any(|(_, r)| r.url == repo.url) {
            bail!("Repo with URL {} already exists", repo.url);
        }

        let id = self.repos().insert(repo)?;
        // Write back with correct ID
        let mut repo = repo.clone();
        repo.id = id;
        self.repos().update(id, &repo)?;
        Ok(id)
    }

    /// Delete a repo by ID.
    pub fn delete(&self, id: u64) -> Result<bool> {
        Ok(self.repos().delete(id)?)
    }

    /// Add a tag to an existing repo (deduplicates).
    pub fn add_tag(&self, id: u64, tag: &str) -> Result<()> {
        let coll = self.repos();
        let mut repo = coll
            .get(id)?
            .ok_or_else(|| anyhow::anyhow!("No repo found with id {id}"))?;

        let tags_vec: Vec<&str> = repo
            .tags
            .split(',')
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .collect();

        if tags_vec.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
            return Ok(()); // Tag already exists
        }

        if repo.tags.is_empty() {
            repo.tags = tag.to_string();
        } else {
            repo.tags = format!("{},{}", repo.tags, tag);
        }

        coll.update(id, &repo)?;
        Ok(())
    }

    /// Remove a tag from an existing repo.
    pub fn remove_tag(&self, id: u64, tag: &str) -> Result<()> {
        let coll = self.repos();
        let mut repo = coll
            .get(id)?
            .ok_or_else(|| anyhow::anyhow!("No repo found with id {id}"))?;

        repo.tags = repo
            .tags
            .split(',')
            .map(|t| t.trim())
            .filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case(tag))
            .collect::<Vec<_>>()
            .join(",");

        coll.update(id, &repo)?;
        Ok(())
    }

    /// Full-text search across owner, name, description, tags, notes.
    pub fn search(&self, text: &str) -> Result<Vec<Repository>> {
        let all: Vec<(u64, Repository)> = self.repos().list_all()?;
        let records: Vec<Repository> = all
            .into_iter()
            .map(|(id, mut r)| {
                r.id = id;
                r
            })
            .collect();

        if text.is_empty() {
            return Ok(records);
        }

        let needle = text.to_lowercase();
        let q = Query::new()
            .filter(move |r: &Repository| {
                r.owner.to_lowercase().contains(&needle)
                    || r.name.to_lowercase().contains(&needle)
                    || r.description
                        .as_ref()
                        .map(|d| d.to_lowercase().contains(&needle))
                        .unwrap_or(false)
                    || r.tags.to_lowercase().contains(&needle)
                    || r.notes
                        .as_ref()
                        .map(|n| n.to_lowercase().contains(&needle))
                        .unwrap_or(false)
            })
            .order_by(|a: &Repository, b: &Repository| b.collected_at.cmp(&a.collected_at));

        let results: Vec<Repository> = q.execute(&records).into_iter().cloned().collect();
        Ok(results)
    }

    /// Get store statistics.
    pub fn stats(&self) -> Result<RepoStoreStats> {
        let repo_count = self.repos().count()?;
        let db_stats = self.db.stats()?;
        Ok(RepoStoreStats {
            total_repos: repo_count,
            live_keys: db_stats.live_keys,
            data_files: db_stats.data_files,
            total_data_bytes: db_stats.total_data_bytes,
            fragmentation: db_stats.fragmentation,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn test_store() -> (RepoStore, TempDir) {
        let dir = TempDir::new().unwrap();
        let store = RepoStore::open(dir.path()).unwrap();
        (store, dir)
    }

    fn sample_repo(owner: &str, name: &str, lang: Option<&str>) -> Repository {
        Repository {
            id: 0,
            url: format!("https://github.com/{owner}/{name}"),
            owner: owner.to_string(),
            name: name.to_string(),
            description: Some(format!("{name} project")),
            language: lang.map(String::from),
            license: None,
            stars: Some(100),
            size_kb: None,
            is_fork: false,
            is_archived: false,
            source_type: "MANUAL".to_string(),
            source_ref: None,
            tags: String::new(),
            notes: None,
            collected_at: chrono::Utc::now().to_rfc3339(),
            last_reviewed: None,
        }
    }

    #[test]
    fn add_and_list_repos() {
        let (store, _dir) = test_store();
        let repo = sample_repo("torvalds", "linux", Some("C"));
        let id = store.add(&repo).unwrap();
        assert!(id > 0);

        let repos = store.list(None, None, 50).unwrap();
        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0].owner, "torvalds");
        assert_eq!(repos[0].id, id);
    }

    #[test]
    fn get_by_id() {
        let (store, _dir) = test_store();
        let repo = sample_repo("rust-lang", "rust", Some("Rust"));
        let id = store.add(&repo).unwrap();

        let loaded = store.get(id).unwrap().unwrap();
        assert_eq!(loaded.name, "rust");
        assert_eq!(loaded.id, id);

        // Non-existent ID
        assert!(store.get(9999).unwrap().is_none());
    }

    #[test]
    fn search_by_text() {
        let (store, _dir) = test_store();
        store
            .add(&sample_repo("tokio-rs", "tokio", Some("Rust")))
            .unwrap();
        store
            .add(&sample_repo("serde-rs", "serde", Some("Rust")))
            .unwrap();

        let results = store.search("tokio").unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "tokio");
    }

    #[test]
    fn add_and_remove_tags() {
        let (store, _dir) = test_store();
        let id = store.add(&sample_repo("test", "repo", None)).unwrap();

        store.add_tag(id, "async").unwrap();
        store.add_tag(id, "runtime").unwrap();
        let repo = store.get(id).unwrap().unwrap();
        assert_eq!(repo.tags, "async,runtime");

        // Duplicate tag is ignored
        store.add_tag(id, "async").unwrap();
        let repo = store.get(id).unwrap().unwrap();
        assert_eq!(repo.tags, "async,runtime");

        store.remove_tag(id, "async").unwrap();
        let repo = store.get(id).unwrap().unwrap();
        assert_eq!(repo.tags, "runtime");
    }

    #[test]
    fn delete_repo() {
        let (store, _dir) = test_store();
        let id = store
            .add(&sample_repo("test", "deleteme", None))
            .unwrap();
        assert!(store.delete(id).unwrap());
        assert!(store.get(id).unwrap().is_none());
        assert_eq!(store.list(None, None, 50).unwrap().len(), 0);
    }

    #[test]
    fn stats_reporting() {
        let (store, _dir) = test_store();
        store
            .add(&sample_repo("a", "repo1", Some("Rust")))
            .unwrap();
        store
            .add(&sample_repo("b", "repo2", Some("Go")))
            .unwrap();

        let stats = store.stats().unwrap();
        assert_eq!(stats.total_repos, 2);
        assert!(stats.live_keys > 0);
    }

    #[test]
    fn list_filters_by_language() {
        let (store, _dir) = test_store();
        store
            .add(&sample_repo("a", "rust-proj", Some("Rust")))
            .unwrap();
        store
            .add(&sample_repo("b", "go-proj", Some("Go")))
            .unwrap();
        store
            .add(&sample_repo("c", "rust-proj2", Some("Rust")))
            .unwrap();

        let rust_repos = store.list(None, Some("Rust"), 50).unwrap();
        assert_eq!(rust_repos.len(), 2);

        let go_repos = store.list(None, Some("Go"), 50).unwrap();
        assert_eq!(go_repos.len(), 1);
    }

    #[test]
    fn url_uniqueness_enforced() {
        let (store, _dir) = test_store();
        let repo = sample_repo("test", "dup", None);
        store.add(&repo).unwrap();

        let result = store.add(&repo);
        assert!(result.is_err());
    }
}
