//! 通过宿主私有状态分别读写账号规则和编排设置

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

const TIERS: Record = Record {
    namespace: "tiers",
    key: "accounts",
};
pub(crate) const WEIGHTS: Record = Record {
    namespace: "weights",
    key: "settings",
};

pub(crate) struct Record {
    namespace: &'static str,
    key: &'static str,
}

fn invalid(_: serde_json::Error) -> PluginFault {
    PluginFault::new(ErrorCode::Fault, "Invalid plugin state.")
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

impl Record {
    pub(crate) async fn load<T: DeserializeOwned>(
        &self,
        host: &HostClient,
    ) -> Result<Option<(u64, T)>, PluginFault> {
        let result: StateGetResult = callback(
            host,
            STATE_GET,
            StateGetRequest {
                namespace: self.namespace.into(),
                key: self.key.into(),
            },
        )
        .await?;
        match result.record {
            None => Ok(None),
            Some(record) => Ok(Some((
                record.version,
                serde_json::from_value(record.value).map_err(invalid)?,
            ))),
        }
    }

    pub(crate) async fn save(
        &self,
        host: &HostClient,
        expected_version: Option<u64>,
        value: &impl Serialize,
    ) -> Result<u64, PluginFault> {
        let result: StatePutResult = callback(
            host,
            STATE_PUT,
            StatePutRequest {
                namespace: self.namespace.into(),
                key: self.key.into(),
                value: serde_json::to_value(value).map_err(invalid)?,
                expected_version,
            },
        )
        .await?;
        Ok(result.version)
    }
}

pub async fn load(host: &HostClient) -> Result<(Option<u64>, Rules), PluginFault> {
    Ok(match TIERS.load(host).await? {
        Some((version, rules)) => (Some(version), rules),
        None => (None, Rules::new()),
    })
}

pub async fn save(
    host: &HostClient,
    version: Option<u64>,
    rules: &Rules,
) -> Result<u64, PluginFault> {
    TIERS.save(host, version, rules).await
}
