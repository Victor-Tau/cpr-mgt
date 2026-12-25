//! 通过 CPR 管理接口编辑账号额度策略并查询重置卡

use std::collections::{BTreeMap, BTreeSet};

use futures_util::{StreamExt, stream};
use gateway_plugin_sdk::{
    call::management::ManagementRequest,
    client::{HostClient, TypedCall},
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use tokio::sync::Mutex;

use crate::{
    gateway::{GatewayError, admin, update_accounts},
    management::{Reply, account_ids, reply},
};

const BATCH_SIZE: usize = 16;
const CONCURRENCY: usize = 4;
const QUOTA_PATH: &str = "/api/admin/accounts/quota";
const RESET_CREDITS_PATH: &str = "/api/admin/accounts/reset-credits";
const AUTOMATION_PATH: &str = "/api/admin/accounts/reset-credits/automation";

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct AccountQuota {
    capabilities: Capabilities,
    quota: Quota,
    quota_settings: BTreeMap<String, BucketSettings>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct Capabilities {
    quota_settings_supported: bool,
    reset_credits: bool,
    consume_reset_credit: bool,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Quota {
    windows: Vec<Window>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Window {
    key: String,
    account_wide: bool,
    limit_name: Option<String>,
    window_label_display: String,
}

#[derive(Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct BucketSettings {
    limit_percent: Option<u8>,
    warmup: Option<Warmup>,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Warmup {
    model: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BucketChange {
    #[serde(default, deserialize_with = "present")]
    limit_percent: Option<Option<u8>>,
    #[serde(default, deserialize_with = "present")]
    warmup: Option<Option<Warmup>>,
}

fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}

impl BucketChange {
    fn valid(&self) -> bool {
        (self.limit_percent.is_some() || self.warmup.is_some())
            && self
                .limit_percent
                .flatten()
                .is_none_or(|limit| (1..=100).contains(&limit))
            && self
                .warmup
                .as_ref()
                .and_then(Option::as_ref)
                .is_none_or(|warmup| {
                    let model = &warmup.model;
                    !model.is_empty()
                        && model.len() <= 128
                        && model.trim() == model
                        && !model.chars().any(char::is_control)
                })
    }
}

impl AccountQuota {
    fn apply(&mut self, changes: &BTreeMap<String, BucketChange>) -> Result<(), GatewayError> {
        for (key, change) in changes {
            let window = self.quota.windows.iter().find(|window| &window.key == key);
            if !window.map_or_else(|| self.quota_settings.contains_key(key), |w| w.account_wide) {
                return Err(GatewayError(format!("额度桶 {key} 已不可设置，请刷新账号")));
            }
            let settings = self.quota_settings.entry(key.clone()).or_default();
            if let Some(limit) = change.limit_percent {
                settings.limit_percent = limit;
            }
            if let Some(warmup) = &change.warmup {
                settings.warmup.clone_from(warmup);
            }
            if *settings == BucketSettings::default() {
                self.quota_settings.remove(key);
            }
        }
        Ok(())
    }
}

async fn save_quota(
    host: &HostClient,
    id: &str,
    changes: &BTreeMap<String, BucketChange>,
) -> Result<serde_json::Value, GatewayError> {
    #[derive(Deserialize)]
    struct QuotaResponse {
        account: AccountQuota,
    }
    let response: QuotaResponse = admin(host, QUOTA_PATH, &[("accountId", id)], None).await?;
    let mut account = response.account;
    if !account.capabilities.quota_settings_supported {
        return Err(GatewayError("账号不支持额度桶设置".into()));
    }
    let previous = account.quota_settings.clone();
    account.apply(changes)?;
    if previous != account.quota_settings {
        update_accounts(
            host,
            &[id],
            json!({ "quotaSettings": account.quota_settings }),
        )
        .await?;
    }
    Ok(json!(account.quota_settings))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Credit {
    status: Option<String>,
    title: Option<String>,
    expires_at_display: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Credits {
    available_count: u64,
    credits: Vec<Credit>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Automation {
    enabled: bool,
    also_on_expiry: bool,
    weekly_trigger_remaining_percent: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Batch<T> {
    account_ids: Vec<String>,
    action: T,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum Action {
    Quota {
        changes: BTreeMap<String, BucketChange>,
    },
    Automation {
        enabled: Option<bool>,
    },
    Credits,
}

impl Action {
    fn valid_for(&self, path: &str) -> bool {
        match (self, path) {
            (Self::Quota { changes }, "quota-settings") => {
                !changes.is_empty()
                    && changes.iter().all(|(key, change)| {
                        !key.is_empty()
                            && key.len() <= 256
                            && !key.chars().any(char::is_control)
                            && change.valid()
                    })
            }
            (Self::Automation { .. }, "reset-credit-automation")
            | (Self::Credits, "reset-credits") => true,
            _ => false,
        }
    }

    async fn run(&self, host: &HostClient, id: &str) -> Result<serde_json::Value, GatewayError> {
        match self {
            Self::Quota { changes } => save_quota(host, id, changes).await,
            Self::Automation { enabled } => {
                let result: Automation = match enabled {
                    Some(enabled) => {
                        let body = json!({ "accountId": id, "enabled": enabled });
                        admin(host, AUTOMATION_PATH, &[], Some(body)).await?
                    }
                    None => admin(host, AUTOMATION_PATH, &[("accountId", id)], None).await?,
                };
                Ok(json!(result))
            }
            Self::Credits => {
                let mut result: Credits =
                    admin(host, RESET_CREDITS_PATH, &[("accountId", id)], None).await?;
                result
                    .credits
                    .retain(|credit| credit.status.as_deref() == Some("available"));
                Ok(json!(result))
            }
        }
    }
}

pub(crate) async fn handle(call: TypedCall<ManagementRequest>, quota_writes: &Mutex<()>) -> Reply {
    let Ok(batch) = serde_json::from_slice::<Batch<Action>>(&call.payload) else {
        return reply(400, json!({ "message": "账号操作格式无效" }));
    };
    if call.request.method != "POST"
        || !batch.action.valid_for(&call.request.path)
        || batch.account_ids.is_empty()
        || batch.account_ids.len() > BATCH_SIZE
        || batch.account_ids.iter().collect::<BTreeSet<_>>().len() != batch.account_ids.len()
    {
        return reply(400, json!({ "message": "账号操作参数无效" }));
    }
    let ids = account_ids(&call.host).await?;
    // 同一插件会话中串行处理额度桶批次，确保合并时读取前一次保存的结果。
    let _quota_write = if matches!(&batch.action, Action::Quota { .. }) {
        Some(quota_writes.lock().await)
    } else {
        None
    };
    let host = &call.host;
    let action = &batch.action;
    let results = stream::iter(batch.account_ids.into_iter().map(|id| {
        let permitted = ids.contains(&id);
        async move {
            let result = if permitted {
                action.run(host, &id).await
            } else {
                Err(GatewayError("OpenAI 账号已不在列表中，请刷新账号".into()))
            };
            match result {
                Ok(data) => json!({ "accountId": id, "data": data }),
                Err(error) => json!({ "accountId": id, "error": error.0 }),
            }
        }
    }))
    .buffer_unordered(CONCURRENCY)
    .collect::<Vec<_>>()
    .await;
    reply(200, results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_only_selected_fields_of_selected_buckets() {
        let mut quota: AccountQuota = serde_json::from_value(json!({
            "quotaSettings": {
                "daily": { "limitPercent": 50, "warmup": { "model": "gpt-5" } },
                "weekly": { "limitPercent": 80, "warmup": null }
            }
        }))
        .unwrap();
        let changes = serde_json::from_value(json!({ "daily": { "limitPercent": null } })).unwrap();
        quota.apply(&changes).unwrap();
        assert_eq!(
            json!(quota.quota_settings),
            json!({
                "daily": { "limitPercent": null, "warmup": { "model": "gpt-5" } },
                "weekly": { "limitPercent": 80, "warmup": null }
            })
        );

        let changes = serde_json::from_value(json!({ "daily": { "warmup": null } })).unwrap();
        quota.apply(&changes).unwrap();
        assert!(!quota.quota_settings.contains_key("daily"));
        assert_eq!(quota.quota_settings["weekly"].limit_percent, Some(80));
    }

    #[test]
    fn rejects_noop_or_invalid_changes_and_non_account_wide_buckets() {
        for change in [
            json!({}),
            json!({ "limitPercent": 0 }),
            json!({ "warmup": { "model": " " } }),
        ] {
            let change: BucketChange = serde_json::from_value(change).unwrap();
            assert!(!change.valid());
        }
        let mut quota: AccountQuota = serde_json::from_value(json!({
            "quota": { "windows": [
                { "key": "model", "accountWide": false, "windowLabelDisplay": "model" }
            ] }
        }))
        .unwrap();
        let changes = serde_json::from_value(json!({ "model": { "limitPercent": 80 } })).unwrap();
        assert!(quota.apply(&changes).is_err());
        assert!(quota.quota_settings.is_empty());
    }
}
