//! 用真实 SDK 会话验证管理写入、请求分流、正文保留与换号行为

use gateway_plugin_sdk::{
    CallContext, Frame, Handshake, Manifest, Message, PROTOCOL_VERSION, Stage,
    call::{
        data::ACCOUNTS_LIST,
        host::{STATE_GET, STATE_PUT},
        middleware::NEXT_METHOD,
    },
    client::{PluginSession, SessionConfig, read_frame, write_frame},
};
use serde_json::{Value, json};
use tokio::io::{DuplexStream, duplex, split};

struct Host {
    pipe: DuplexStream,
    id: u64,
    record: Value,
    forwarded: Option<Vec<u8>>,
}

impl Host {
    async fn start() -> Self {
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
            configuration: json!({}),
            contributes: manifest.contributes,
        };
        write_frame(&mut pipe, &Frame::control(Message::Hello { handshake }))
            .await
            .unwrap();
        assert!(matches!(
            read_frame(&mut pipe).await.unwrap().message,
            Message::Ready { .. }
        ));
        Self {
            pipe,
            id: 1,
            record: Value::Null,
            forwarded: None,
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
                        STATE_GET => json!({"record":self.record}),
                        STATE_PUT => {
                            assert_eq!(params["expected_version"], self.record["version"]);
                            let version = self.record["version"].as_u64().unwrap_or_default() + 1;
                            self.record = json!({"version":version,"schema_version":1,"value":params["value"]});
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

    async fn save(&mut self, version: Option<u64>, changes: Value) -> u64 {
        let (result,_) = self.invoke(Stage::Management,"management.handle",
            json!({"method":"POST","path":"policies","query":"","content_type":"application/json"}),
            serde_json::to_vec(&json!({"version":version,"changes":changes})).unwrap()).await;
        result["status"].as_u64().unwrap()
    }
    async fn attempt(&mut self, account: &str, model: &str, body: &str) -> String {
        self.invoke(
            Stage::Attempt,
            "middleware.handle",
            json!({
                "settings_sources":{},"request_id":"req","client_key_id":"k","account_group_ids":[],
                "mount":"attempt","attempt_index":self.id,"operation":"generate",
                "protocol":"openai","provider":"openai","model":model,"account_id":account,
                "endpoint":"/v1/responses","transport":"http_sse"
            }),
            body.as_bytes().to_vec(),
        )
        .await;
        String::from_utf8(self.forwarded.take().unwrap()).unwrap()
    }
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
    assert_eq!(host.attempt("a", "other", body).await, "");
    assert_eq!(
        host.attempt("b", "m", r#"{"model":"m"}"#).await,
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
    let (response, bytes) = host
        .invoke(
            Stage::Management,
            "management.handle",
            json!({"method":"GET","path":"settings","query":""}),
            vec![],
        )
        .await;
    assert_eq!(response["status"], 200);
    let settings: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(settings["planTypes"], "plus");
    let (invalid, _) = host
        .invoke(
            Stage::Management,
            "management.handle",
            json!({"method":"POST","path":"settings","query":"","content_type":"application/json"}),
            serde_json::to_vec(&json!({"minWeight":50,"maxWeight":10})).unwrap(),
        )
        .await;
    assert_eq!(invalid["status"], 400);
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
    assert_eq!(host.record["version"], 1);
    assert_eq!(host.record["value"]["a"]["mode"], "fast");
    host.send(Message::Shutdown, vec![]).await;
}
