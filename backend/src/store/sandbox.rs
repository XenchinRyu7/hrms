use crate::store::memory::MemoryStore;
use chrono::{DateTime, Duration, Utc};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

pub struct SandboxSession {
    pub store: Arc<MemoryStore>,
    #[allow(dead_code)]
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct SandboxManager {
    sessions: Arc<RwLock<HashMap<String, SandboxSession>>>,
}

impl SandboxManager {
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Retrieve an existing active sandbox store or instantiate a fresh one (7-day TTL)
    pub async fn get_or_create(&self, sandbox_id: &str) -> Arc<MemoryStore> {
        let now = Utc::now();
        {
            let read_guard = self.sessions.read().await;
            if let Some(session) = read_guard.get(sandbox_id) {
                if session.expires_at > now {
                    return session.store.clone();
                }
            }
        }

        // Needs creation or renewal because expired/missing
        let mut write_guard = self.sessions.write().await;
        let fresh_store = Arc::new(MemoryStore::new_sandbox());
        let session = SandboxSession {
            store: fresh_store.clone(),
            created_at: now,
            expires_at: now + Duration::days(7),
        };
        write_guard.insert(sandbox_id.to_string(), session);
        fresh_store
    }

    /// Reset an isolated sandbox session back to initial empty sandbox state
    pub async fn reset(&self, sandbox_id: &str) -> Arc<MemoryStore> {
        let now = Utc::now();
        let mut write_guard = self.sessions.write().await;
        let fresh_store = Arc::new(MemoryStore::new_sandbox());
        let session = SandboxSession {
            store: fresh_store.clone(),
            created_at: now,
            expires_at: now + Duration::days(7),
        };
        write_guard.insert(sandbox_id.to_string(), session);
        fresh_store
    }

    /// Remove all expired sandbox sessions older than 7 days
    pub async fn cleanup_expired(&self) -> usize {
        let now = Utc::now();
        let mut write_guard = self.sessions.write().await;
        let initial_count = write_guard.len();
        write_guard.retain(|_, session| session.expires_at > now);
        initial_count.saturating_sub(write_guard.len())
    }
}
