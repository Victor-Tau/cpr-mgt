//! 通过宿主私有状态读写同一版本的账号规则

use crate::policy::Rule;
use gateway_plugin_sdk::{
    ErrorCode, PluginFault,
    call::host::{
        STATE_GET, STATE_PUT, StateGetRequest, StateGetResult, StatePutRequest, StatePutResult,
    },
    client::{HostClient, SessionError},
};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;

pub type Rules = BTreeMap<String, Rule>;

const NAMESPACE: &str = "tiers";
const KEY: &str = "accounts";

fn invalid(_: serde_json::Error) -> PluginFault {
    PluginFault::new(ErrorCode::Fault, "Invalid account policy state.")
}

async fn callback<T: DeserializeOwned>(
    host: &HostClient,
    method: &str,
    input: impl Serialize,
) -> Result<T, PluginFault> {
    let params = serde_json::to_value(input).map_err(invalid)?;
    let reply = host
        .call(method, params, Vec::new())
        .await
        .map_err(SessionError::into_plugin_fault)?;
    serde_json::from_value(reply.result).map_err(invalid)
}

pub async fn load(host: &HostClient) -> Result<(Option<u64>, Rules), PluginFault> {
    let result: StateGetResult = callback(
        host,
        STATE_GET,
        StateGetRequest {
            namespace: NAMESPACE.into(),
            key: KEY.into(),
        },
    )
    .await?;
    match result.record {
        None => Ok((None, Rules::new())),
        Some(record) => Ok((
            Some(record.version),
            serde_json::from_value(record.value).map_err(invalid)?,
        )),
    }
}

pub async fn save(
    host: &HostClient,
    expected_version: Option<u64>,
    rules: &Rules,
) -> Result<u64, PluginFault> {
    let result: StatePutResult = callback(
        host,
        STATE_PUT,
        StatePutRequest {
            namespace: NAMESPACE.into(),
            key: KEY.into(),
            value: serde_json::to_value(rules).map_err(invalid)?,
            expected_version,
        },
    )
    .await?;
    Ok(result.version)
}
