//! 每个插件会话共享一份账号规则。管理接口始终直接读取宿主。
use crate::state::Rules;
use gateway_plugin_sdk::PluginFault;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

const TTL: Duration = Duration::from_secs(1);

struct Snapshot {
    loaded: Instant,
    rules: Arc<Rules>,
}

#[derive(Default)]
pub(crate) struct RuleCache(RwLock<Option<Snapshot>>);

impl RuleCache {
    pub(crate) async fn get(
        &self,
        load: impl Future<Output = Result<Rules, PluginFault>>,
    ) -> Result<Arc<Rules>, PluginFault> {
        if let Some(snapshot) = self.0.read().await.as_ref()
            && snapshot.loaded.elapsed() < TTL
        {
            return Ok(snapshot.rules.clone());
        }

        // 并发过期只回源一次。失效也持有同一写锁，旧读取不会覆盖失效操作。
        let mut slot = self.0.write().await;
        if let Some(snapshot) = slot.as_ref()
            && snapshot.loaded.elapsed() < TTL
        {
            return Ok(snapshot.rules.clone());
        }
        let loaded = Instant::now();
        let rules = Arc::new(load.await?);
        *slot = Some(Snapshot {
            loaded,
            rules: rules.clone(),
        });
        Ok(rules)
    }

    pub(crate) async fn invalidate(&self) {
        *self.0.write().await = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gateway_plugin_sdk::ErrorCode;
    use std::cell::Cell;

    #[tokio::test]
    async fn concurrent_misses_share_one_load_and_expired_errors_retry() {
        let cache = RuleCache::default();
        let reads = Cell::new(0);
        let load = || async {
            reads.set(reads.get() + 1);
            tokio::task::yield_now().await;
            Ok(Rules::new())
        };
        let results = futures_util::future::join_all((0..64).map(|_| cache.get(load()))).await;
        assert!(results.iter().all(Result::is_ok));
        assert_eq!(reads.get(), 1);

        cache.0.write().await.as_mut().unwrap().loaded -= TTL;
        let failure = async { Err(PluginFault::new(ErrorCode::Fault, "unavailable")) };
        assert!(cache.get(failure).await.is_err());
        cache.get(load()).await.unwrap();
        assert_eq!(reads.get(), 2);
    }
}
