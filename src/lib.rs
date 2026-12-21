//! 从同一份清单构建管理页面与账号档位中间件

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
    let weights = std::sync::Arc::new(weights::App::new(
        serde_json::from_value(handshake.configuration.clone())?,
        handshake.artifact_sha256.clone(),
    ));
    Ok(PluginBuilder::from_manifest(manifest)?
        .middleware(policy::attempt)?
        .management(registration, move |call| {
            let weights = weights.clone();
            async move {
                match call.request.path.as_str() {
                    "policies" => management::handle(call).await,
                    _ => weights.handle(call).await,
                }
            }
        })?
        .build()?)
}
