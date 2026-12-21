//! 在宿主提供的标准输入输出上运行插件会话

use gateway_plugin_sdk::client::{PluginSession, SessionConfig};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = PluginSession::accept(
        tokio::io::stdin(),
        tokio::io::stdout(),
        SessionConfig::default(),
    )
    .await?;
    session.set_call_budgets(gateway_plugin_sdk::CallBudgets::from([(
        gateway_plugin_sdk::Stage::Management,
        170_000,
    )]))?;
    let plugin = cpr_mgt::plugin(session.handshake())?;
    session.run(plugin).await?;
    Ok(())
}
