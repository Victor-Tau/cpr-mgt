//! 用真实 SDK 会话验证管理写入、请求分流、正文保留与换号行为

use gateway_plugin_sdk::{
    CallContext, Capability, Frame, Handshake, Manifest, Message, PROTOCOL_VERSION, Stage,
    call::{
        data::ACCOUNTS_LIST,
        host::{STATE_GET, STATE_PUT},
        middleware::{
            NEXT_METHOD,
            http::{BODY_READ_METHOD, DISPATCH_METHOD},
        },
    },
    client::{PluginSession, SessionConfig, read_frame, write_frame},
};
use serde_json::{Value, json};
use tokio::io::{DuplexStream, duplex, split};

struct Host {
    pipe: DuplexStream,
    id: u64,
    records: Value,
    tier_reads: usize,
    forwarded: Option<Vec<u8>>,
    automation_enabled: bool,
}

impl Host {
    async fn start() -> Self {
        Self::with_configuration(json!({})).await
    }

    async fn with_configuration(configuration: Value) -> Self {
        let (mut pipe, plugin) = duplex(65536);
        let (reader, writer) = split(plugin);
        tokio::spawn(async move {
            let session = PluginSession::accept(reader, writer, SessionConfig::default())
                .await
                .unwrap();
            let app = cpr_mgt::plugin(session.handshake()).unwrap();
            session.run(app).await.unwrap();
        });
        let manifest = Manifest::from_author_slice(include_bytes!("../plugin.json")).unwrap();
        let handshake = Handshake {
            protocol_version: PROTOCOL_VERSION,
            plugin_id: manifest.plugin_id().unwrap(),
            artifact_sha256: "test".into(),
            instance_id: "test".into(),
            generation: 1,
            incarnation: "test".into(),
            configuration,
            contributes: manifest.contributes,
        };
        write_frame(&mut pipe, &Frame::control(Message::Hello { handshake }))
            .await
            .unwrap();
        assert!(matches!(
            read_frame(&mut pipe).await.unwrap().message,
            Message::Ready {
                protocol_version: 9,
                ..
            }
        ));
        Self {
            pipe,
            id: 1,
            records: json!({}),
            tier_reads: 0,
            forwarded: None,
            automation_enabled: true,
        }
    }

    async fn send(&mut self, message: Message, payload: Vec<u8>) {
        write_frame(&mut self.pipe, &Frame { message, payload })
            .await
            .unwrap();
    }

    async fn invoke(
        &mut self,
        stage: Stage,
        method: &str,
        params: Value,
        payload: Vec<u8>,
    ) -> (Value, Vec<u8>) {
        let id = self.id;
        self.id += 2;
        self.forwarded = None;
        let context = CallContext {
            request: None,
            call_id: id,
            instance_id: "test".into(),
            generation: 1,
            incarnation: "test".into(),
            stage,
            timeout_ms: 2000,
            resource_stream: stage == Stage::Attempt,
            resource_scope_id: id.to_string(),
            request_id: Some("req".into()),
            attempt_id: None,
            account_id: params["account_id"].as_str().map(str::to_owned),
            credential_revision: None,
        };
        self.send(
            Message::Call {
                id,
                method: method.into(),
                context,
                params,
            },
            payload,
        )
        .await;
        if stage == Stage::Attempt {
            self.send(
                Message::Credit {
                    id,
                    bytes: 65536,
                    frames: 2,
                },
                vec![],
            )
            .await;
        }
        let mut bodies = std::collections::BTreeMap::new();
        loop {
            let frame = read_frame(&mut self.pipe).await.unwrap();
            match frame.message {
                Message::Suspend { .. } | Message::CallbackConsumed { .. } => {}
                Message::Resume { id, epoch } => {
                    self.send(Message::Resumed { id, epoch }, vec![]).await
                }
                Message::Callback {
                    id, method, params, ..
                } => {
                    let mut payload = Vec::new();
                    let result = match method.as_str() {
                        ACCOUNTS_LIST => {
                            let q: Value = serde_json::from_slice(&frame.payload).unwrap();
                            assert_eq!(q["provider_id"], "openai");
                            let first = q["cursor"].is_null();
                            let account = if first { "a" } else { "b" };
                            payload=serde_json::to_vec(&json!({"schema_version":1,"next_cursor":first.then_some("more"),
                                "accounts":[{"account_id":account,"name":account,"provider_id":"openai","group_ids":[],"enabled":true,"updated_at_ms":1}]
                            })).unwrap();
                            json!({})
                        }
                        DISPATCH_METHOD => {
                            let uri = params["uri"].as_str().unwrap();
                            let data = match (params["method"].as_str().unwrap(), uri) {
                                (
                                    "GET",
                                    "/api/admin/accounts/reset-credits/automation?accountId=a",
                                ) => {
                                    assert!(frame.payload.is_empty());
                                    self.automation_status()
                                }
                                ("POST", "/api/admin/accounts/reset-credits/automation") => {
                                    let body: Value =
                                        serde_json::from_slice(&frame.payload).unwrap();
                                    assert_eq!(body, json!({"accountId": "a", "enabled": false}));
                                    self.automation_enabled = false;
                                    self.automation_status()
                                }
                                ("GET", uri) => admin_data(uri),
                                _ => panic!("unexpected admin request {params}"),
                            };
                            bodies.insert(
                                id.to_string(),
                                serde_json::to_vec(&json!({"code":200,"data":data})).unwrap(),
                            );
                            json!({"status":200,"version":"HTTP/1.1","headers":[],"session":false,
                                "body":{"kind":"handle","handle":id.to_string()}})
                        }
                        BODY_READ_METHOD => {
                            if let Some(data) = bodies.remove(params["handle"].as_str().unwrap()) {
                                payload = data;
                                json!({"eof":false})
                            } else {
                                json!({"eof":true})
                            }
                        }
                        STATE_GET => {
                            if params["namespace"] == "tiers" {
                                self.tier_reads += 1;
                            }
                            json!({"record":self.records[params["namespace"].as_str().unwrap()]})
                        }
                        STATE_PUT => {
                            let record = &mut self.records[params["namespace"].as_str().unwrap()];
                            assert_eq!(params["expected_version"], record["version"]);
                            let version = record["version"].as_u64().unwrap_or_default() + 1;
                            *record = json!({"version":version,"schema_version":1,"value":params["value"]});
                            json!({"version":version})
                        }
                        NEXT_METHOD => {
                            assert!(self.forwarded.replace(frame.payload).is_none());
                            assert_eq!(
                                params["body"],
                                if self.forwarded.as_ref().unwrap().is_empty() {
                                    "preserve"
                                } else {
                                    "replace"
                                }
                            );
                            json!({"response":"response","protocol":"openai","status":200,"body":{"handle":"stream","framing":"sse_event"}})
                        }
                        _ => panic!("unexpected callback {method}"),
                    };
                    self.send(Message::Result { id, result }, payload).await;
                }
                Message::Result { result, .. } => {
                    if stage == Stage::Attempt {
                        assert_eq!(result["body"]["kind"], "pass_through");
                        assert_eq!(result["body"]["body"]["handle"], "stream");
                        assert!(matches!(
                            read_frame(&mut self.pipe).await.unwrap().message,
                            Message::End { error: None, .. }
                        ));
                    }
                    return (result, frame.payload);
                }
                other => panic!("{other:?}"),
            }
        }
    }

    fn automation_status(&self) -> Value {
        json!({
            "enabled": self.automation_enabled,
            "leadMinutes": 10,
            "alsoOnExpiry": true,
            "weeklyTriggerRemainingPercent": 0,
            "nextDiscoveryAtDisplay": null,
            "nextConsumeAtDisplay": null,
            "lastResult": null
        })
    }

    async fn manage(&mut self, path: &str, body: Option<Value>) -> (u64, Value) {
        let mut params = json!({"method":"GET","path":path,"query":""});
        let payload = if let Some(body) = body {
            params["method"] = json!("POST");
            params["content_type"] = json!("application/json");
            serde_json::to_vec(&body).unwrap()
        } else {
            vec![]
        };
        let (response, bytes) = self
            .invoke(Stage::Management, "management.handle", params, payload)
            .await;
        (
            response["status"].as_u64().unwrap(),
            serde_json::from_slice(&bytes).unwrap(),
        )
    }

    async fn save(&mut self, version: Option<u64>, changes: Value) -> u64 {
        self.manage(
            "policies",
            Some(json!({"version":version,"changes":changes})),
        )
        .await
        .0
    }

    async fn attempt(&mut self, account: &str, model: &str, body: &str) -> String {
        self.attempt_with_relation(account, model, body, "unknown")
            .await
    }

    async fn attempt_with_relation(
        &mut self,
        account: &str,
        model: &str,
        body: &str,
        relation: &str,
    ) -> String {
        self.invoke(
            Stage::Attempt,
            "middleware.handle",
            json!({
                "settings_sources":{},"request_id":"req","client_key_id":"k","account_group_ids":[],
                "mount":"attempt","attempt_index":self.id,"operation":"generate",
                "protocol":"openai","provider":"openai","model":model,"account_id":account,
                "account_relation":relation,
                "endpoint":"/v1/responses","transport":"http_sse"
            }),
            body.as_bytes().to_vec(),
        )
        .await;
        String::from_utf8(self.forwarded.take().unwrap()).unwrap()
    }
}

#[tokio::test]
async fn attempts_share_rules_until_management_changes_them() {
    let mut host = Host::start().await;
    for _ in 0..32 {
        assert_eq!(host.attempt("a", "m", "{}").await, "");
    }
    assert_eq!(host.tier_reads, 1);
    let rules = json!({"a":{"mode":"fast","models":[]}});
    assert_eq!(host.save(None, rules).await, 200);
    assert_eq!(host.tier_reads, 2);
    for _ in 0..32 {
        assert_eq!(
            host.attempt("a", "m", "{}").await,
            r#"{"service_tier":"priority"}"#
        );
        assert_eq!(host.attempt("b", "m", "{}").await, "");
    }
    assert_eq!(host.tier_reads, 3);
    assert_eq!(host.save(Some(1), json!({"a":null})).await, 200);
    assert_eq!(host.attempt("a", "m", "{}").await, "");
    assert_eq!(host.tier_reads, 5);
    host.send(Message::Shutdown, vec![]).await;
}

#[tokio::test]
async fn account_switch_uses_saved_rules_and_preserves_unmatched_requests() {
    let mut host = Host::start().await;
    assert_eq!(
        host.save(
            None,
            json!({"a":{"mode":"fast","models":["m"]},"b":{"mode":"ultrafast","models":[]}})
        )
        .await,
        200
    );
    assert_eq!(host.save(None, json!({"b":null})).await, 409);
    let body = r#"{"model":"m","extra":{"service_tier":"flex","n":123456789012345678901},"service_tier":null}"#;
    assert_eq!(
        host.attempt("a", "m", body).await,
        body.replace("null", "\"priority\"")
    );
    assert_eq!(
        host.attempt_with_relation("a", "other", body, "same").await,
        ""
    );
    assert_eq!(
        host.attempt_with_relation("b", "m", r#"{"model":"m"}"#, "different")
            .await,
        r#"{"model":"m","service_tier":"ultrafast"}"#
    );
    assert_eq!(
        host.save(
            Some(1),
            json!({"a":null,"b":{"mode":"disabled","models":[]}})
        )
        .await,
        200
    );
    assert_eq!(host.attempt("a", "m", body).await, "");
    assert_eq!(
        host.attempt("b", "m", r#"{"model":"m","service_tier":"flex"}"#)
            .await,
        ""
    );
    assert_eq!(
        host.attempt("b", "m", r#"{"model":"m","service_tier":"priority"}"#)
            .await,
        r#"{"model":"m","service_tier":"default"}"#
    );
    host.send(Message::Shutdown, vec![]).await;
}

#[tokio::test]
async fn account_and_weight_pages_share_one_management_session() {
    let mut host = Host::start().await;
    let (_, bytes) = host
        .invoke(
            Stage::Registration,
            "management.register",
            json!({}),
            vec![],
        )
        .await;
    let directory: Value = serde_json::from_slice(&bytes).unwrap();
    let pages = directory["pages"].as_array().unwrap();
    assert!(pages.iter().any(|p| p["id"] == "accounts"));
    assert!(pages.iter().any(|p| p["id"] == "subscription-weights"));
    let (status, form) = host.manage("settings", None).await;
    assert_eq!(status, 200);
    assert_eq!(form["settings"]["planTypes"], json!(["plus"]));
    let mut update = json!({"version":form["version"],"settings":form["settings"]});
    update["settings"]["minWeight"] = json!(50);
    update["settings"]["maxWeight"] = json!(10);
    assert_eq!(host.manage("settings", Some(update.clone())).await.0, 400);
    update["settings"]["maxWeight"] = json!(70);
    assert_eq!(host.manage("settings", Some(update)).await.0, 200);
    assert_eq!(
        host.save(
            None,
            json!({"a":{"mode":"fast","models":[]}, "b":{"mode":"ultrafast","models":[]}})
        )
        .await,
        200
    );
    assert_eq!(
        host.save(
            Some(1),
            json!({"a":null, "b":{"mode":"disabled","models":["*"]}})
        )
        .await,
        400
    );
    assert_eq!(host.records["tiers"]["version"], 1);
    assert_eq!(host.records["tiers"]["value"]["a"]["mode"], "fast");
    host.send(Message::Shutdown, vec![]).await;
}

fn admin_data(uri: &str) -> Value {
    let (path, query) = uri.split_once('?').unwrap();
    let query =
        form_urlencoded::parse(query.as_bytes()).collect::<std::collections::BTreeMap<_, _>>();
    if path == "/api/admin/accounts/subscription" {
        assert_eq!(query["accountId"], "acct_b");
        return json!({"expiresAt":"2020-01-01T00:00:00Z","expiresAtDisplay":"2020-01-01",
            "isActive":false,"isDelinquent":true,"delinquentSinceDisplay":"2019-12-30","graceEndsAt":"2020-01-03T00:00:00Z","graceEndsAtDisplay":"2020-01-03"});
    }
    let page = &*query["page"];
    let items = match path {
        "/api/admin/account-groups/options" => {
            assert_eq!(query["enabled"], "true");
            match page {
                "1" => json!([{"id":"a","name":"一组"}]),
                "2" => json!([{"id":"b","name":"二组"}]),
                _ => panic!("unexpected page {page}"),
            }
        }
        "/api/admin/accounts" => {
            assert_eq!(query["provider"], "openai");
            if let Some(group) = query.get("groupId") {
                assert_eq!(group, "b");
                return json!({"items":[
                    {"id":"acct_b","name":"B","planType":"ProLite","enabled":true,"weight":60,"capabilities":{"subscription":true}},
                    {"id":"acct_skip","name":"C","planType":"prolite","enabled":true,"weight":30,"capabilities":{"subscription":true}}
                ],"page":{"totalPages":1}});
            }
            match page {
                "1" => json!([
                    {"planType":"Plus","planTypeDisplay":"Plus","capabilities":{"subscription":true}},
                    {"planType":null,"planTypeDisplay":"未知套餐","capabilities":{"subscription":true}},
                    {"planType":"api","planTypeDisplay":"API","capabilities":{"subscription":false}}
                ]),
                "2" => json!([
                    {"planType":"plus","planTypeDisplay":"Plus","capabilities":{"subscription":true}},
                    {"planType":"prolite","planTypeDisplay":"ProLite","capabilities":{"subscription":true}},
                    {"planType":"unknown","planTypeDisplay":"未知套餐","capabilities":{"subscription":true}}
                ]),
                _ => panic!("unexpected page {page}"),
            }
        }
        _ => panic!("unexpected admin path {path}"),
    };
    json!({"items":items,"page":{"totalPages":2}})
}

#[tokio::test]
async fn weight_settings_use_all_host_choices_and_persist_independently() {
    let legacy = json!({"groupIds":"a", "planTypes":"Team，pro,TEAM", "excludedAccountIds":"acct_skip", "minWeight":4});
    let mut host = Host::with_configuration(legacy.clone()).await;
    let (status, form) = host.manage("settings", None).await;
    assert_eq!(status, 200);
    assert_eq!(
        form["groups"],
        json!([{"id":"a","name":"一组"},{"id":"b","name":"二组"}])
    );
    assert_eq!(form["plans"], json!({"plus":"Plus","prolite":"ProLite"}));
    assert_eq!(form["settings"]["groupIds"], json!(["a"]));
    assert_eq!(form["settings"]["planTypes"], json!(["team", "pro"]));
    let mut update = json!({"version":form["version"],"settings":form["settings"]});
    update["settings"]["groupIds"] = json!(["b"]);
    update["settings"]["planTypes"] = json!([]);
    assert_eq!(host.manage("settings", Some(update.clone())).await.0, 400);
    update["settings"]["planTypes"] = json!(["prolite", "plus"]);
    assert_eq!(
        host.manage("settings", Some(update.clone())).await,
        (200, json!({"changed":true}))
    );
    assert_eq!(host.manage("settings", Some(update.clone())).await.0, 409);
    let (_, options) = host.manage("options", None).await;
    assert_eq!(options["groups"], json!([{"id":"b","name":"二组"}]));
    assert_eq!(options["planTypes"], json!(["prolite", "plus"]));

    let mut query = json!({"version":form["version"],"groupIds":["b"],"planTypes":["prolite"],"order":"expiresAt"});
    assert_eq!(host.manage("preview", Some(query.clone())).await.0, 409);
    query["version"] = options["version"].clone();
    let (status, preview) = host.manage("preview", Some(query)).await;
    assert_eq!(status, 200);
    assert_eq!(preview["rows"][0]["suggestedWeight"], 4);
    assert_eq!(preview["rows"][0]["expiresAt"], "2020-01-03");
    assert_eq!(preview["rows"][0]["isActive"], false);
    assert_eq!(preview["rows"][0]["isDelinquent"], true);
    assert_eq!(preview["rows"][0]["delinquentSince"], "2019-12-30");
    assert_eq!(preview["rows"][0]["graceEndsAt"], "2020-01-03");
    assert_eq!(preview["rows"][1]["status"], "excluded");
    assert!(preview["rows"][1]["isDelinquent"].is_null());
    assert!(preview["previewId"].is_string());
    update["version"] = options["version"].clone();
    update["settings"]["groupIds"] = json!([]);
    assert_eq!(host.manage("settings", Some(update.clone())).await.0, 200);
    let apply = json!({"previewId":preview["previewId"],"accountIds":["acct_b"]});
    assert_eq!(host.manage("apply", Some(apply)).await.0, 409);

    host.send(Message::Shutdown, vec![]).await;
    let mut restarted = Host::with_configuration(legacy).await;
    restarted.records = host.records;
    let (_, saved) = restarted.manage("settings", None).await;
    assert_eq!(saved["settings"], update["settings"]);
    assert_eq!(
        restarted.manage("options", None).await.1["groups"],
        form["groups"]
    );
    restarted.send(Message::Shutdown, vec![]).await;
}

#[tokio::test]
async fn automation_reads_the_host_trigger_and_only_updates_the_account_switch() {
    let mut host = Host::start().await;
    let path = "reset-credit-automation";
    let query = json!({"accountIds": ["a"], "action": {"type": "automation"}});
    let mut status =
        json!({"enabled": true, "alsoOnExpiry": true, "weeklyTriggerRemainingPercent": 0});
    assert_eq!(
        host.manage(path, Some(query.clone())).await,
        (200, json!([{"accountId": "a", "data": status}]))
    );
    let mut update = query.clone();
    update["action"]["enabled"] = json!(false);
    status["enabled"] = json!(false);
    let expected = (200, json!([{"accountId": "a", "data": status}]));
    assert_eq!(host.manage(path, Some(update)).await, expected);
    assert_eq!(host.manage(path, Some(query)).await, expected);
    host.send(Message::Shutdown, vec![]).await;
}

#[test]
fn manifest_matches_cpr_3_70_1_from_rc4() {
    let manifest = Manifest::from_author_slice(include_bytes!("../plugin.json")).unwrap();
    for (capability, declaration) in &manifest.contributes {
        assert!(
            capability
                .contract_versions()
                .contains(&declaration.version)
        );
    }
    assert_eq!(manifest.contributes[&Capability::Middleware].version, 7);
    assert_eq!(manifest.contributes[&Capability::Management].version, 2);
    let range = manifest.engines.codex_proxy_rs;
    for version in ["3.70.1-rc.4", "3.70.1-rc.5", "3.70.1"] {
        assert!(range.matches(&version.parse().unwrap()), "{version}");
    }
    for version in [
        "3.68.0-rc.4",
        "3.69.0",
        "3.70.0-rc.1",
        "3.70.0-rc.2",
        "3.70.0-rc.3",
        "3.70.0-rc.4",
        "3.70.0",
        "3.70.1-rc.3",
        "3.70.2",
        "3.71.0",
    ] {
        assert!(!range.matches(&version.parse().unwrap()), "{version}");
    }
}
