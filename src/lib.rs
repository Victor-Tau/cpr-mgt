//! 从同一份清单构建管理页面与账号档位中间件

mod management;
mod policy;
mod state;

use gateway_plugin_sdk::{
    Manifest,
    client::{AuthorError, ComposedPlugin, PluginBuilder},
};

pub fn plugin() -> Result<ComposedPlugin, AuthorError> {
    let manifest = Manifest::from_author_slice(include_bytes!("../plugin.json"))?;
    let registration = management::registration(&manifest);
    PluginBuilder::from_manifest(manifest)?
        .middleware(policy::attempt)?
        .management(registration, management::handle)?
        .build()
}
