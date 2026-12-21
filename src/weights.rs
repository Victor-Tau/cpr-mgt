//! 管理页面入口、订阅预览与经确认的权重写入

use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use futures_util::{StreamExt, stream};
use gateway_plugin_sdk::{
    ErrorCode, PluginFault,
    call::management::{ManagementRequest, ManagementResponse},
    client::{HostClient, TypedCall, TypedReply},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::{
    gateway::{self, Account, AccountSelection, GatewayError, Group, Subscription},
    ranking::{self, Order, Status, WeightPolicy},
    state::WEIGHTS,
};

const JSON: &str = "application/json";
const PREVIEW_LIFETIME: Duration = Duration::from_secs(600);
const MAX_PREVIEWS: usize = 32;
const SUBSCRIPTION_CONCURRENCY: usize = 8;

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Configuration {
    group_ids: BTreeSet<String>,
    plan_types: Vec<String>,
    excluded_account_ids: String,
    min_weight: u16,
    max_weight: u16,
    ranking_after_days: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    initial_weight: Option<u16>,
}

impl Configuration {
    fn weight_policy(&self) -> Result<WeightPolicy, ApiError> {
        WeightPolicy::new(
            self.min_weight,
            self.max_weight,
            self.ranking_after_days,
            self.initial_weight,
        )
        .map_err(|message| ApiError::new(400, message))
    }

    async fn available_groups(&self, host: &HostClient) -> Result<Vec<Group>, GatewayError> {
        let mut groups = gateway::groups(host).await?;
        if !self.group_ids.is_empty() {
            groups.retain(|group| self.group_ids.contains(&group.id));
        }
        Ok(groups)
    }
}

/// CPR 切换版本时保留旧实例的显式参数，只在尚未保存私有设置时使用
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct InstanceDefaults {
    group_ids: String,
    plan_types: Option<String>,
    excluded_account_ids: String,
    min_weight: Option<u16>,
    max_weight: Option<u16>,
    ranking_after_days: u16,
    initial_weight: Option<u16>,
}

impl From<InstanceDefaults> for Configuration {
    fn from(legacy: InstanceDefaults) -> Self {
        Self {
            group_ids: split_setting(&legacy.group_ids)
                .map(str::to_owned)
                .collect(),
            plan_types: normalized_plans(split_setting(
                legacy.plan_types.as_deref().unwrap_or("plus"),
            )),
            excluded_account_ids: legacy.excluded_account_ids,
            min_weight: legacy.min_weight.unwrap_or(1),
            max_weight: legacy.max_weight.unwrap_or(100),
            ranking_after_days: legacy.ranking_after_days,
            initial_weight: legacy.initial_weight,
        }
    }
}

// 未配置 Plus 时页面默认选中首个套餐，去重须保留选择顺序
fn normalized_plans<'a>(plans: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    plans
        .map(str::to_ascii_lowercase)
        .filter(|plan| seen.insert(plan.clone()))
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SettingsUpdate {
    version: Option<u64>,
    settings: Configuration,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewRequest {
    version: Option<u64>,
    group_ids: BTreeSet<String>,
    plan_types: BTreeSet<String>,
    order: Order,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ApplyRequest {
    preview_id: Uuid,
    account_ids: Vec<String>,
}

struct Preview {
    created_at: Instant,
    valid_until: Option<DateTime<Utc>>,
    request: PreviewRequest,
    selection: AccountSelection,
    weights: BTreeMap<String, u16>,
}

impl Preview {
    fn is_valid(&self) -> bool {
        self.created_at.elapsed() < PREVIEW_LIFETIME
            && self
                .valid_until
                .is_none_or(|deadline| deadline > Utc::now())
    }
}

pub(crate) struct App {
    defaults: Configuration,
    previews: Mutex<BTreeMap<Uuid, Preview>>,
    applying: Mutex<()>,
}

struct ApiError {
    status: u16,
    message: String,
}

impl ApiError {
    fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

impl From<GatewayError> for ApiError {
    fn from(error: GatewayError) -> Self {
        Self::new(502, error.0)
    }
}

type Response = (u16, Value);

fn split_setting(value: &str) -> impl Iterator<Item = &str> {
    value
        .split([',', '，', '\n'])
        .map(str::trim)
        .filter(|item| !item.is_empty())
}

fn parse<T: DeserializeOwned>(payload: &[u8]) -> Result<T, ApiError> {
    serde_json::from_slice(payload).map_err(|_| ApiError::new(400, "请求参数无效"))
}

fn ok(body: Value) -> Response {
    (200, body)
}

impl App {
    pub(crate) fn new(defaults: InstanceDefaults) -> Self {
        Self {
            defaults: defaults.into(),
            previews: Mutex::default(),
            applying: Mutex::default(),
        }
    }

    async fn settings(&self, host: &HostClient) -> Result<(Option<u64>, Configuration), ApiError> {
        match WEIGHTS.load(host).await {
            Ok(Some((version, settings))) => Ok((Some(version), settings)),
            Ok(None) => Ok((None, self.defaults.clone())),
            Err(_) => Err(ApiError::new(502, "读取编排设置失败，请重新加载")),
        }
    }

    pub(crate) async fn handle(
        &self,
        call: TypedCall<ManagementRequest>,
    ) -> Result<TypedReply<ManagementResponse>, PluginFault> {
        let result = match (call.request.method.as_str(), call.request.path.as_str()) {
            ("GET", "options") => self.options(&call.host).await,
            ("GET", "settings") => self.settings_form(&call.host).await,
            ("POST", "settings") => match parse(&call.payload) {
                Ok(update) => self.save_settings(&call.host, update).await,
                Err(error) => Err(error),
            },
            ("POST", "preview") => match parse(&call.payload) {
                Ok(request) => self.preview(&call.host, request).await,
                Err(error) => Err(error),
            },
            ("POST", "apply") => match parse(&call.payload) {
                Ok(request) => self.apply(&call.host, request).await,
                Err(error) => Err(error),
            },
            _ => Err(ApiError::new(404, "管理接口不存在")),
        };
        let (status, body) =
            result.unwrap_or_else(|error| (error.status, json!({ "message": error.message })));
        let payload = serde_json::to_vec(&body)
            .map_err(|_| PluginFault::new(ErrorCode::Fault, "无法生成管理接口响应"))?;
        Ok(TypedReply::new(ManagementResponse {
            status,
            content_type: JSON.into(),
            headers: Vec::new(),
        })
        .with_payload(payload))
    }

    async fn settings_form(&self, host: &HostClient) -> Result<Response, ApiError> {
        let (version, settings) = self.settings(host).await?;
        let (groups, plans) = tokio::try_join!(gateway::groups(host), gateway::plans(host))?;
        Ok(ok(json!({
            "version": version,
            "settings": settings,
            "groups": groups,
            "plans": plans,
        })))
    }

    async fn save_settings(
        &self,
        host: &HostClient,
        update: SettingsUpdate,
    ) -> Result<Response, ApiError> {
        let SettingsUpdate {
            version,
            mut settings,
        } = update;
        settings.plan_types = normalized_plans(settings.plan_types.iter().map(String::as_str));
        settings.weight_policy()?;
        if settings.plan_types.is_empty()
            || settings
                .plan_types
                .iter()
                .any(|plan| plan.trim().is_empty())
        {
            return Err(ApiError::new(400, "请至少选择一个订阅套餐"));
        }
        if settings.group_ids.iter().any(|id| id.trim().is_empty()) {
            return Err(ApiError::new(400, "分组 ID 不能为空"));
        }
        if settings
            .initial_weight
            .is_some_and(|weight| !(1..=100).contains(&weight))
        {
            return Err(ApiError::new(
                400,
                "未满排序天数时的权重必须介于 1 和 100 之间",
            ));
        }
        let _writing = self
            .applying
            .try_lock()
            .map_err(|_| ApiError::new(409, "正在保存设置或应用权重，请稍后再试"))?;
        let stale = || ApiError::new(409, "编排设置已变更，请重新打开设置后再试");
        let (current_version, current) = self.settings(host).await?;
        if version != current_version {
            return Err(stale());
        }
        if current == settings {
            return Ok(ok(json!({ "changed": false })));
        }
        WEIGHTS
            .save(host, version, &settings)
            .await
            .map_err(|error| match error.code {
                ErrorCode::Conflict => stale(),
                ErrorCode::Capacity => ApiError::new(413, "编排设置超出存储限额"),
                _ => ApiError::new(502, "保存结果未确认，请重新打开编排设置核对"),
            })?;
        self.previews.lock().await.clear();
        Ok(ok(json!({ "changed": true })))
    }

    async fn options(&self, host: &HostClient) -> Result<Response, ApiError> {
        let (version, settings) = self.settings(host).await?;
        let weight_policy = settings.weight_policy()?;
        Ok(ok(json!({
            "version": version,
            "groups": settings.available_groups(host).await?,
            "planTypes": settings.plan_types,
            "weightPolicy": weight_policy,
        })))
    }

    async fn query_account<'a>(
        excluded: &BTreeSet<&str>,
        host: &HostClient,
        account: &'a Account,
    ) -> (&'a Account, Result<Subscription, Status>) {
        let period = if excluded.contains(account.id.as_str()) {
            Err(Status::Excluded)
        } else if !account.enabled {
            Err(Status::Disabled)
        } else if !account.capabilities.subscription {
            Err(Status::Unsupported)
        } else {
            gateway::subscription(host, &account.id)
                .await
                .ok()
                .flatten()
                .ok_or(Status::Unknown)
        };
        (account, period)
    }

    async fn preview(
        &self,
        host: &HostClient,
        request: PreviewRequest,
    ) -> Result<Response, ApiError> {
        let (version, settings) = self.settings(host).await?;
        if request.version != version {
            return Err(ApiError::new(409, "编排设置已变更，请刷新页面后重新查询"));
        }
        let weight_policy = settings.weight_policy()?;
        if request.group_ids.is_empty() || request.plan_types.is_empty() {
            return Err(ApiError::new(400, "请选择账号分组和订阅套餐"));
        }
        if request
            .plan_types
            .iter()
            .any(|plan| !settings.plan_types.contains(plan))
        {
            return Err(ApiError::new(400, "所选套餐不在插件配置范围内"));
        }
        let selection = Self::selected_accounts(host, &settings, &request).await?;
        let excluded: BTreeSet<_> = split_setting(&settings.excluded_account_ids).collect();
        let queries: Vec<_> = selection
            .accounts
            .values()
            .map(|account| Self::query_account(&excluded, host, account))
            .collect();
        let results = stream::iter(queries)
            .buffer_unordered(SUBSCRIPTION_CONCURRENCY)
            .collect::<Vec<_>>()
            .await;
        let rows = ranking::rank(&results, request.order, Utc::now(), weight_policy);
        let weights: BTreeMap<_, _> = rows
            .iter()
            .filter_map(|row| {
                let weight = row.suggested_weight?;
                (weight != row.current_weight).then(|| (row.id.to_owned(), weight))
            })
            .collect();
        if weights.is_empty() {
            return Ok(ok(json!({ "previewId": null, "rows": rows })));
        }
        let preview_id = Uuid::new_v4();
        let body = json!({ "previewId": preview_id, "rows": rows });
        let valid_until = rows.iter().filter_map(|row| row.valid_until).min();
        let mut previews = self.previews.lock().await;
        previews.retain(|_, preview| preview.is_valid());
        if previews.len() >= MAX_PREVIEWS
            && let Some((id, _)) = previews
                .iter()
                .min_by_key(|(_, preview)| preview.created_at)
        {
            let id = *id;
            previews.remove(&id);
        }
        previews.insert(
            preview_id,
            Preview {
                created_at: Instant::now(),
                valid_until,
                request,
                selection,
                weights,
            },
        );
        Ok(ok(body))
    }

    async fn selected_accounts(
        host: &HostClient,
        settings: &Configuration,
        request: &PreviewRequest,
    ) -> Result<AccountSelection, ApiError> {
        let available_groups: BTreeSet<_> = settings
            .available_groups(host)
            .await?
            .into_iter()
            .map(|group| group.id)
            .collect();
        if !request.group_ids.is_subset(&available_groups) {
            return Err(ApiError::new(
                409,
                "所选分组中有分组已停用、删除或移出配置范围",
            ));
        }
        Ok(gateway::accounts(host, &request.group_ids, &request.plan_types).await?)
    }

    async fn apply(&self, host: &HostClient, request: ApplyRequest) -> Result<Response, ApiError> {
        let _applying = self
            .applying
            .try_lock()
            .map_err(|_| ApiError::new(409, "正在应用另一份预览，请稍后重新查询"))?;
        let preview = self
            .previews
            .lock()
            .await
            .remove(&request.preview_id)
            .filter(Preview::is_valid)
            .ok_or_else(|| ApiError::new(409, "预览已失效，请重新查询"))?;
        let account_ids: BTreeSet<_> = request.account_ids.iter().map(String::as_str).collect();
        if account_ids.is_empty() || account_ids.len() != request.account_ids.len() {
            return Err(ApiError::new(400, "请选择要应用的账号"));
        }
        let mut batches: BTreeMap<u16, Vec<&str>> = BTreeMap::new();
        for account_id in account_ids {
            let weight = preview
                .weights
                .get(account_id)
                .ok_or_else(|| ApiError::new(400, "所选账号不在预览的变更范围内"))?;
            batches.entry(*weight).or_default().push(account_id);
        }

        let (version, settings) = self.settings(host).await?;
        if preview.request.version != version {
            return Err(ApiError::new(409, "编排设置已变更，请刷新页面后重新查询"));
        }
        let current = Self::selected_accounts(host, &settings, &preview.request).await?;
        if current != preview.selection || !preview.is_valid() {
            return Err(ApiError::new(
                409,
                "账号资料、分组成员、权重或订阅状态已变化，请重新查询",
            ));
        }

        let mut applied = 0;
        for (weight, ids) in batches.into_iter().rev() {
            for batch in ids.chunks(1000) {
                if let Err(error) = gateway::update_weight(host, batch, weight).await {
                    return Ok((
                        502,
                        json!({ "message": format!("已确认更新 {applied} 个账号，后续批次未确认：{}。请重新查询当前权重", error.0), "applied": applied }),
                    ));
                }
                applied += batch.len();
            }
        }
        Ok(ok(json!({ "applied": applied })))
    }
}
