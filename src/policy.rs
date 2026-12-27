//! 选号后按实际账号及上游模型改写 Responses 顶层服务档位

use crate::{cache::RuleCache, state};
use gateway_plugin_sdk::{
    ErrorCode, PluginFault,
    client::{MiddlewareResponse, RequestCall},
};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{MapAccess, Visitor},
};
use serde_json::value::RawValue;
use std::{collections::BTreeSet, fmt, sync::Arc};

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

pub async fn attempt(
    mut call: RequestCall,
    cache: Arc<RuleCache>,
) -> Result<MiddlewareResponse, PluginFault> {
    let head = &call.request.head;
    if head.provider.as_deref() == Some("openai")
        && head.protocol == "openai"
        && head.operation == "generate"
        && let Some(id) = head.account_id.as_ref()
    {
        let rules = cache
            .get(async { Ok(state::load(&call.host).await?.1) })
            .await?;
        if let Some(rule) = rules.get(id)
            && (rule.models.is_empty()
                || head.model.as_ref().is_some_and(|m| rule.models.contains(m)))
        {
            rewrite(&mut call.request.body, rule.mode)?;
        }
    }
    call.next.run(call.request).await
}

#[derive(Deserialize)]
#[serde(field_identifier)]
enum Field {
    #[serde(rename = "service_tier")]
    Tier,
    #[serde(other)]
    Other,
}

// 只借用目标字段，跳过其他值。重复键沿用原有的最后一个值。
struct TierVisitor;

impl<'de> Visitor<'de> for TierVisitor {
    type Value = (bool, Option<&'de RawValue>);

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a Responses request object")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut empty = true;
        let mut tier = None;
        while let Some(key) = map.next_key::<Field>()? {
            empty = false;
            let value = map.next_value::<&RawValue>()?;
            if matches!(key, Field::Tier) {
                tier = Some(value);
            }
        }
        Ok((empty, tier))
    }
}

fn rewrite(body: &mut Arc<Vec<u8>>, mode: Mode) -> Result<bool, PluginFault> {
    let mut deserializer = serde_json::Deserializer::from_slice(body);
    let invalid = |_| PluginFault::new(ErrorCode::InvalidInput, "Invalid Responses request body.");
    let (empty, value) = deserializer.deserialize_map(TierVisitor).map_err(invalid)?;
    deserializer.end().map_err(invalid)?;
    let raw = value.map(RawValue::get);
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
        Mode::Disabled => return Ok(false),
    };
    if current.as_deref() == Some(tier) {
        return Ok(false);
    }
    let (range, replacement) = if let Some(value) = raw {
        let start = value.as_ptr() as usize - body.as_ptr() as usize;
        (start..start + value.len(), format!("\"{tier}\""))
    } else {
        let end = body.iter().rposition(|&c| c == b'}').expect("JSON object");
        let comma = if empty { "" } else { "," };
        (end..end, format!("{comma}\"service_tier\":\"{tier}\""))
    };
    let body = Arc::make_mut(body);
    body.reserve_exact(replacement.len().saturating_sub(range.len()));
    body.splice(range, replacement.bytes());
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_only_last_top_level_tier_and_preserves_formatting() {
        let input = r#" { "service_tier":"fast", "nested":{"service_tier":"fast"}, "service_\u0074ier":" FAST " } "#;
        let mut body = input.as_bytes().to_vec();
        body.reserve(32);
        let mut body = Arc::new(body);
        let ptr = body.as_ptr();
        assert!(rewrite(&mut body, Mode::Disabled).unwrap());
        assert_eq!(body.as_ptr(), ptr);
        assert_eq!(body.as_slice(), input.replace(" FAST ", "default").as_bytes());
        assert!(!rewrite(&mut body, Mode::Disabled).unwrap());
    }

    #[test]
    fn shares_unchanged_body_and_preserves_original_on_write() {
        let original = Arc::new(br#"{"service_tier":"priority"}"#.to_vec());
        let mut body = original.clone();
        assert!(!rewrite(&mut body, Mode::Fast).unwrap());
        assert!(Arc::ptr_eq(&body, &original));
        assert!(rewrite(&mut body, Mode::Ultrafast).unwrap());
        assert_eq!(original.as_slice(), br#"{"service_tier":"priority"}"#);
        assert_eq!(body.as_slice(), br#"{"service_tier":"ultrafast"}"#);
    }

    #[test]
    fn validates_the_whole_object_before_editing() {
        let mut body = Arc::new(b"{}  ".to_vec());
        assert!(rewrite(&mut body, Mode::Fast).unwrap());
        assert_eq!(body.as_slice(), br#"{"service_tier":"priority"}  "#);
        assert!(!rewrite(&mut body, Mode::Fast).unwrap());
        for bad in ["[]", "{} {}", r#"{"service_tier":"fast","x":}"#] {
            let mut body = Arc::new(bad.as_bytes().to_vec());
            assert!(rewrite(&mut body, Mode::Fast).is_err());
            assert_eq!(body.as_slice(), bad.as_bytes());
        }
    }
}
