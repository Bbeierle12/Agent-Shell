use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Repository — the core model for the repo catalog
// ---------------------------------------------------------------------------

fn default_source_type() -> String {
    "MANUAL".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Repository {
    pub id: u64,
    pub url: String,
    pub owner: String,
    pub name: String,
    pub description: Option<String>,
    pub language: Option<String>,
    pub license: Option<String>,
    #[serde(default)]
    pub stars: Option<i64>,
    pub size_kb: Option<i64>,
    #[serde(default)]
    pub is_fork: bool,
    #[serde(default)]
    pub is_archived: bool,
    #[serde(default = "default_source_type")]
    pub source_type: String,
    pub source_ref: Option<String>,
    #[serde(default)]
    pub tags: String,
    pub notes: Option<String>,
    #[serde(default, alias = "date_added")]
    pub collected_at: String,
    pub last_reviewed: Option<String>,
}

// ---------------------------------------------------------------------------
// GitHub API response types (for POST /v1/repos fetching)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct GitHubRepoResponse {
    #[allow(dead_code)]
    pub full_name: String,
    pub description: Option<String>,
    pub language: Option<String>,
    pub stargazers_count: i64,
    pub html_url: String,
    pub license: Option<GitHubLicense>,
    #[serde(default)]
    pub size: Option<i64>,
    #[serde(default)]
    pub fork: bool,
    #[serde(default)]
    pub archived: bool,
}

#[derive(Debug, Deserialize)]
pub struct GitHubLicense {
    pub spdx_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_round_trip_serde() {
        let repo = Repository {
            id: 42,
            url: "https://github.com/test/repo".into(),
            owner: "test".into(),
            name: "repo".into(),
            description: Some("A test repo".into()),
            language: Some("Rust".into()),
            license: Some("MIT".into()),
            stars: Some(100),
            size_kb: Some(5000),
            is_fork: false,
            is_archived: false,
            source_type: "GH_ARCHIVE".into(),
            source_ref: Some("2026-02-27T00".into()),
            tags: "test".into(),
            notes: None,
            collected_at: "2026-02-27T00:00:00Z".into(),
            last_reviewed: None,
        };
        let json = serde_json::to_string(&repo).unwrap();
        let deser: Repository = serde_json::from_str(&json).unwrap();
        assert_eq!(deser.id, 42);
        assert_eq!(deser.license.as_deref(), Some("MIT"));
        assert_eq!(deser.source_type, "GH_ARCHIVE");
    }

    #[test]
    fn default_fields_when_missing() {
        let json = r#"{
            "id": 1,
            "url": "https://github.com/test/repo",
            "owner": "test",
            "name": "repo",
            "collected_at": "2026-03-01T00:00:00Z"
        }"#;
        let repo: Repository = serde_json::from_str(json).unwrap();
        assert!(!repo.is_fork);
        assert!(!repo.is_archived);
        assert_eq!(repo.source_type, "MANUAL");
        assert!(repo.tags.is_empty());
        assert!(repo.stars.is_none());
    }
}
