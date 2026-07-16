use agent_core::agent_loop::AgentLoop;
use agent_core::config::AppConfig;
use agent_core::session::SessionManager;
use agent_core::tool_registry::ToolRegistry;
use agent_plugins::PluginRegistry;
use agent_skills::SkillIndexer;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::repos::RepoStore;

/// Shared application state for the server.
#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub tool_registry: Arc<ToolRegistry>,
    pub session_manager: Arc<RwLock<SessionManager>>,
    pub agent_loop: Arc<AgentLoop>,
    pub plugin_registry: Arc<RwLock<PluginRegistry>>,
    pub skill_indexer: Arc<SkillIndexer>,
    pub repo_store: Option<Arc<RepoStore>>,
}

impl AppState {
    pub fn new(
        config: AppConfig,
        tool_registry: Arc<ToolRegistry>,
        plugin_registry: Arc<RwLock<PluginRegistry>>,
        skill_indexer: Arc<SkillIndexer>,
    ) -> anyhow::Result<Self> {
        let session_manager = SessionManager::new(&config)?;
        let agent_loop = AgentLoop::new(config.clone(), tool_registry.clone())?;

        // Open the repo store at the default data directory.
        let repo_store = Self::open_repo_store(&config);

        Ok(Self {
            config,
            tool_registry,
            session_manager: Arc::new(RwLock::new(session_manager)),
            agent_loop: Arc::new(agent_loop),
            plugin_registry,
            skill_indexer,
            repo_store,
        })
    }

    /// Attempt to open the repo store. Returns None on failure (non-fatal).
    fn open_repo_store(config: &AppConfig) -> Option<Arc<RepoStore>> {
        let data_dir = config
            .session
            .history_dir
            .clone()
            .unwrap_or_else(|| AppConfig::data_dir().join("sessions"));
        let repo_dir = data_dir.parent().unwrap_or(&data_dir).join("repos");

        match RepoStore::open(&repo_dir) {
            Ok(store) => {
                tracing::info!("Repo store opened at {}", repo_dir.display());
                Some(Arc::new(store))
            }
            Err(e) => {
                tracing::warn!("Failed to open repo store at {}: {e}", repo_dir.display());
                None
            }
        }
    }
}
