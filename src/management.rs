//! 注册管理页面，分页读取 OpenAI 账号并按版本合并修改

use crate::{policy::Rule, state};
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
        routes: ["GET", "POST"]
            .into_iter()
            .map(|method| ManagementRoute {
                method: method.into(),
                path: "policies".into(),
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
        pages: vec![ManagementPage {
            id: "accounts".into(),
            title: manifest.display_name.clone(),
            description: Some("为 OpenAI Responses 账号设置服务档位，按实际选中的账号生效".into()),
            entry: "web/index.html".into(),
            icon: None,
        }],
        callbacks: vec![],
    }
}

#[derive(Serialize)]
struct Account {
    id: String,
    name: String,
    email: Option<String>,
    enabled: bool,
}

async fn accounts(host: &HostClient) -> Result<Vec<Account>, PluginFault> {
    let mut items = Vec::new();
    let mut cursor = None;
    loop {
        let page = host
            .account_facts(AccountFactsQuery {
                provider_id: Some("openai".into()),
                cursor,
                limit: 200,
            })
            .await?;
        items.extend(page.accounts.into_iter().map(|item| Account {
            id: item.account_id,
            name: item.name,
            email: item.email,
            enabled: item.enabled,
        }));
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

type Reply = Result<TypedReply<ManagementResponse>, PluginFault>;

fn reply(status: u16, value: impl Serialize) -> Reply {
    let bytes = serde_json::to_vec(&value)
        .map_err(|_| PluginFault::new(ErrorCode::Fault, "Cannot encode policies."))?;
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

pub async fn handle(call: TypedCall<ManagementRequest>) -> Reply {
    if call.request.path != "policies" || !matches!(call.request.method.as_str(), "GET" | "POST") {
        return reply(404, json!({"message":"未找到管理接口"}));
    }
    let list = accounts(&call.host).await?;
    let (version, mut rules) = state::load(&call.host).await?;
    let ids: std::collections::BTreeSet<_> =
        list.iter().map(|account| account.id.as_str()).collect();
    rules.retain(|id, _| ids.contains(id.as_str()));
    if call.request.method == "GET" {
        return reply(
            200,
            json!({"accounts": list, "version": version, "rules": rules}),
        );
    }

    let Ok(update) = serde_json::from_slice::<Update>(&call.payload) else {
        return reply(400, json!({"message":"账号规则格式无效"}));
    };
    if version != update.version {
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
    match state::save(&call.host, version, &rules).await {
        Ok(version) => reply(200, json!({"version":version,"rules":rules})),
        Err(e) if e.code == ErrorCode::Conflict => conflict(),
        Err(e) if e.code == ErrorCode::Capacity => {
            reply(413, json!({"message":"规则超出存储限额，请减少模型数量"}))
        }
        Err(e) => Err(e),
    }
}
