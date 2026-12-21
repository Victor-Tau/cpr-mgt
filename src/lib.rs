//! 从同一份清单构建管理页面与账号档位中间件

mod account_settings;
mod cache;
mod gateway;
mod management;
mod policy;
mod ranking;
mod state;
mod weights;

use gateway_plugin_sdk::{
    Handshake, Manifest,
    client::{ComposedPlugin, PluginBuilder},
};

pub fn plugin(handshake: &Handshake) -> Result<ComposedPlugin, Box<dyn std::error::Error>> {
    let manifest = Manifest::from_author_slice(include_bytes!("../plugin.json"))?;
    let registration = management::registration(&manifest);
    let defaults = serde_json::from_value(handshake.configuration.clone())?;
    let cache = std::sync::Arc::new(cache::RuleCache::default());
    let middleware_cache = cache.clone();
    let weights = std::sync::Arc::new(weights::App::new(defaults));
    let quota_writes = std::sync::Arc::new(tokio::sync::Mutex::new(()));
    Ok(PluginBuilder::from_manifest(manifest)?
        .middleware(move |call| policy::attempt(call, middleware_cache.clone()))?
        .management(registration, move |call| {
            let cache = cache.clone();
            let weights = weights.clone();
            let quota_writes = quota_writes.clone();
            async move {
                match call.request.path.as_str() {
                    "policies" => management::handle(call, &cache).await,
                    "quota-settings" | "reset-credit-automation" | "reset-credits" => {
                        account_settings::handle(call, &quota_writes).await
                    }
                    _ => weights.handle(call).await,
                }
            }
        })?
        .build()?)
}
