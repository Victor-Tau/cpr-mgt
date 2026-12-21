//! 选号后按实际账号及上游模型改写 Responses 顶层服务档位

use crate::state;
use gateway_plugin_sdk::{
    ErrorCode, PluginFault,
    client::{MiddlewareResponse, RequestCall},
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Fast,
    Ultrafast,
    Disabled,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub mode: Mode,
    pub models: BTreeSet<String>,
}

pub async fn attempt(mut call: RequestCall) -> Result<MiddlewareResponse, PluginFault> {
    let head = &call.request.head;
    if head.provider.as_deref() == Some("openai")
        && head.protocol == "openai"
        && head.operation == "generate"
        && let Some(id) = head.account_id.as_ref()
        && let Some(rule) = state::load(&call.host).await?.1.get(id)
        && (rule.models.is_empty() || head.model.as_ref().is_some_and(|m| rule.models.contains(m)))
        && let Some(body) = rewrite(&call.request.body, rule.mode)?
    {
        call.request.replace_body(body);
    }
    call.next.run(call.request).await
}

fn rewrite(body: &[u8], mode: Mode) -> Result<Option<Vec<u8>>, PluginFault> {
    // 借用原始值，只替换档位所在的字节，保留工具参数、数字精度和未知字段
    let fields: BTreeMap<String, &RawValue> = serde_json::from_slice(body).map_err(|_| {
        PluginFault::new(ErrorCode::InvalidInput, "Invalid Responses request body.")
    })?;
    let raw = fields.get("service_tier").map(|v| v.get());
    let current = raw.and_then(|v| serde_json::from_str::<String>(v).ok());
    let tier = match mode {
        Mode::Fast => "priority",
        Mode::Ultrafast => "ultrafast",
        Mode::Disabled
            if current.as_deref().is_some_and(|value| {
                ["priority", "fast", "ultrafast"]
                    .iter()
                    .any(|s| value.trim().eq_ignore_ascii_case(s))
            }) =>
        {
            "default"
        }
        Mode::Disabled => return Ok(None),
    };
    if current.as_deref() == Some(tier) {
        return Ok(None);
    }
    let (start, end, replacement) = if let Some(value) = raw {
        let start = value.as_ptr() as usize - body.as_ptr() as usize;
        (start, start + value.len(), format!("\"{tier}\""))
    } else {
        let end = body.iter().rposition(|&c| c == b'}').expect("JSON object");
        let comma = if fields.is_empty() { "" } else { "," };
        (end, end, format!("{comma}\"service_tier\":\"{tier}\""))
    };
    Ok(Some(
        [&body[..start], replacement.as_bytes(), &body[end..]].concat(),
    ))
}
