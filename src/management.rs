//! 注册管理页面，分页读取 OpenAI 账号并按版本合并修改

use crate::{cache::RuleCache, gateway, policy::Rule, state};
use gateway_plugin_sdk::{
    ErrorCode, Manifest, PluginFault,
    call::{data::AccountFactsQuery, management::*},
    client::{HostClient, TypedCall, TypedReply},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

const JSON: &str = "application/json";

pub fn registration(manifest: &Manifest) -> ManagementRegistration {
    ManagementRegistration {
        routes: [
            ("GET", "policies"),
            ("POST", "policies"),
            ("POST", "quota-settings"),
            ("POST", "reset-credit-automation"),
            ("POST", "reset-credits"),
            ("GET", "options"),
            ("GET", "settings"),
            ("POST", "settings"),
            ("POST", "preview"),
            ("POST", "apply"),
        ]
        .into_iter()
        .map(|(method, path)| ManagementRoute {
            method: method.into(),
            path: path.into(),
            request_content_types: if method == "POST" {
                vec![JSON.into()]
            } else {
                vec![]
            },
            response_content_types: vec![JSON.into()],
        })
        .collect(),
        resources: manifest
            .resources
            .keys()
            .cloned()
            .map(|path| ManagementResource {
                path,
                public: false,
            })
            .collect(),
        pages: vec![
            ManagementPage {
                id: "accounts".into(),
                title: "账号列表".into(),
                description: Some(
                    "查看 OpenAI 账号的套餐、分组和调度状态，批量编辑账号配置".into(),
                ),
                entry: "web/index.html".into(),
                icon: None,
            },
            ManagementPage {
                id: "subscription-weights".into(),
                title: "订阅权重编排".into(),
                description: Some("按订阅周期计算建议权重，确认后更新所选账号".into()),
                entry: "web/index.html".into(),
                icon: None,
            },
        ],
        callbacks: vec![],
    }
}

pub(crate) async fn account_ids(
    host: &HostClient,
) -> Result<std::collections::BTreeSet<String>, PluginFault> {
    let mut items = std::collections::BTreeSet::new();
    let mut cursor = None;
    loop {
        let page = host
            .account_facts(AccountFactsQuery {
                provider_id: Some("openai".into()),
                cursor,
                limit: 200,
            })
            .await?;
        items.extend(page.accounts.into_iter().map(|item| item.account_id));
        cursor = page.next_cursor;
        if cursor.is_none() {
            return Ok(items);
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    version: Option<u64>,
    changes: BTreeMap<String, Option<Rule>>,
}

pub(crate) type Reply = Result<TypedReply<ManagementResponse>, PluginFault>;

pub(crate) fn reply(status: u16, value: impl Serialize) -> Reply {
    let bytes = serde_json::to_vec(&value)
        .map_err(|_| PluginFault::new(ErrorCode::Fault, "Cannot encode management response."))?;
    Ok(TypedReply::new(ManagementResponse {
        status,
        content_type: JSON.into(),
        headers: vec![],
    })
    .with_payload(bytes))
}

fn conflict() -> Reply {
    reply(
        409,
        json!({"message":"规则已在其他页面更新，请重新加载后再编辑"}),
    )
}

pub async fn handle(call: TypedCall<ManagementRequest>, cache: &RuleCache) -> Reply {
    if call.request.path != "policies" || !matches!(call.request.method.as_str(), "GET" | "POST") {
        return reply(404, json!({"message":"未找到管理接口"}));
    }
    if call.request.method == "GET" {
        let list = match gateway::list_accounts(&call.host).await {
            Ok(accounts) => accounts,
            Err(error) => return reply(502, json!({"message":error.0})),
        };
        let (version, rules) = state::load(&call.host).await?;
        return reply(
            200,
            json!({"accounts": list, "version": version, "rules": rules}),
        );
    }
    let ids = account_ids(&call.host).await?;
    let (version, mut rules) = state::load(&call.host).await?;
    rules.retain(|id, _| ids.contains(id));
    let Ok(update) = serde_json::from_slice::<Update>(&call.payload) else {
        return reply(400, json!({"message":"账号规则格式无效"}));
    };
    if version != update.version {
        cache.invalidate().await;
        return conflict();
    }
    for (id, rule) in update.changes {
        if !ids.contains(id.as_str()) {
            return reply(409, json!({"message":"账号列表已变化，请重新加载"}));
        }
        if let Some(rule) = rule {
            if rule.models.iter().any(|m| {
                m.is_empty() || m.trim() != m || m.contains('*') || m.contains(char::is_control)
            }) {
                return reply(
                    400,
                    json!({"message":"请填写完整的上游模型 ID，不支持通配符"}),
                );
            }
            rules.insert(id, rule);
        } else {
            rules.remove(&id);
        }
    }
    let result = state::save(&call.host, version, &rules).await;
    // 写入冲突或回执丢失时也以宿主为准，避免继续使用旧规则。
    cache.invalidate().await;
    match result {
        Ok(version) => reply(200, json!({"version":version,"rules":rules})),
        Err(e) if e.code == ErrorCode::Conflict => conflict(),
        Err(e) if e.code == ErrorCode::Capacity => {
            reply(413, json!({"message":"规则超出存储限额，请减少模型数量"}))
        }
        Err(e) => Err(e),
    }
}
