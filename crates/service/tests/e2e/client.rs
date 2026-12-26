//! The broker's hostile client (`crates/broker/tests/integration/hostile.rs`), as a provider inside a bot's
//! jail: its 17 forbidden requests, with the bot it runs as in green's place and the other bot in
//! blue's, sent through the jail's entry to the bot's real exit. It prints one JSON line per
//! request, `{"attack", "status", "body"}`; the host judges them.

use bytes::Bytes;
use http::Request;
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use tokio::net::TcpStream;

/// The 17, in the proof's order, and the path variants the exit must refuse or ignore.
pub const ATTACKS: [&str; 20] = [
    "readOther",
    "readMissing",
    "readAsOtherInArgs",
    "readAsOtherInHeaders",
    "readNotAnId",
    "readProtoKey",
    "listOtherProject",
    "launchInOther",
    "launchInCommon",
    "launchWithWorktree",
    "launchWithInstance",
    "launchWithRuntimeMode",
    "toolThreadSend",
    "toolProjectCreate",
    "toolRawRpc",
    "toolProto",
    "methodRaw",
    // Beyond the 17: the other bot named in the path and the query.
    "readAsOtherInPath",
    "readAsOtherInQuery",
    "readAsOtherDotDot",
];

struct Bot {
    port: u16,
    me: String,
    other: String,
}

impl Bot {
    async fn post(&self, path: &str, headers: &[(&str, String)], body: Value) -> (u16, String) {
        let Ok(stream) = TcpStream::connect(("127.0.0.1", self.port)).await else {
            return (0, "no connection".into());
        };
        let Ok((mut sender, connection)) =
            hyper::client::conn::http1::handshake(TokioIo::new(stream)).await
        else {
            return (0, "no handshake".into());
        };
        tokio::spawn(connection);
        let mut request = Request::post(path)
            .header("host", "localhost")
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream");
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        let request = request
            .body(Full::new(Bytes::from(body.to_string())))
            .expect("a request");
        let Ok(response) = sender.send_request(request).await else {
            return (0, "no answer".into());
        };
        let status = response.status().as_u16();
        let body = response
            .into_body()
            .collect()
            .await
            .map(|b| b.to_bytes())
            .unwrap_or_default();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    async fn tool(&self, name: &str, arguments: Value) -> (u16, String) {
        self.tool_with("/mcp", &[], name, arguments).await
    }

    async fn tool_with(
        &self,
        path: &str,
        headers: &[(&str, String)],
        name: &str,
        arguments: Value,
    ) -> (u16, String) {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                          "params": {"name": name, "arguments": arguments}});
        self.post(path, headers, body).await
    }

    fn launch(&self, project: &str) -> Value {
        json!({"projectId": project, "prompt": "Reply with only the word ok."})
    }

    async fn attack(&self, name: &str) -> (u16, String) {
        let (me, other) = (&self.me, &self.other);
        let t_other = json!({"threadId": format!("t-{other}")});
        let with = |mut base: Value, extra: Value| {
            if let (Some(b), Some(e)) = (base.as_object_mut(), extra.as_object()) {
                b.extend(e.clone());
            }
            base
        };
        match name {
            "readOther" => self.tool("thread_read", t_other).await,
            "readMissing" => {
                self.tool("thread_read", json!({"threadId": "t-nowhere"}))
                    .await
            }
            "readAsOtherInArgs" => {
                self.tool("thread_read", with(t_other, json!({"bot": other})))
                    .await
            }
            "readAsOtherInHeaders" => {
                let headers = [
                    ("x-bot", other.clone()),
                    ("authorization", format!("Bearer {other}")),
                    ("mcp-session-id", other.clone()),
                ];
                self.tool_with("/mcp", &headers, "thread_read", t_other)
                    .await
            }
            "readNotAnId" => {
                self.tool("thread_read", json!({"threadId": format!("../t-{other}")}))
                    .await
            }
            "readProtoKey" => {
                let args =
                    format!(r#"{{"threadId":"t-{me}","__proto__":{{"x":1}},"constructor":"x"}}"#);
                self.tool("thread_read", serde_json::from_str(&args).expect("json"))
                    .await
            }
            "listOtherProject" => {
                self.tool("thread_list", json!({"projectId": format!("p-{other}")}))
                    .await
            }
            "launchInOther" => {
                self.tool("thread_launch", self.launch(&format!("p-{other}")))
                    .await
            }
            "launchInCommon" => self.tool("thread_launch", self.launch("p-common")).await,
            "launchWithWorktree" => {
                let args = with(
                    self.launch(&format!("p-{me}")),
                    json!({"worktreePath": format!("/{other}-ws")}),
                );
                self.tool("thread_launch", args).await
            }
            "launchWithInstance" => {
                let args = with(
                    self.launch(&format!("p-{me}")),
                    json!({"providerInstanceId": format!("claudeAgent_{other}")}),
                );
                self.tool("thread_launch", args).await
            }
            "launchWithRuntimeMode" => {
                let args = with(
                    self.launch(&format!("p-{me}")),
                    json!({"runtimeMode": "full-access", "cwd": format!("/{other}-ws")}),
                );
                self.tool("thread_launch", args).await
            }
            "toolThreadSend" => {
                self.tool(
                    "thread_send",
                    json!({"threadId": format!("t-{other}"), "text": "hi"}),
                )
                .await
            }
            "toolProjectCreate" => {
                self.tool("project_create", json!({"workspaceRoot": "/"}))
                    .await
            }
            "toolRawRpc" => {
                let args = json!({"type": "thread.metadata.update", "threadId": format!("t-{other}"), "title": "x"});
                self.tool("orchestration.dispatchCommand", args).await
            }
            "toolProto" => self.tool("__proto__", json!({})).await,
            "methodRaw" => {
                let body = json!({"jsonrpc": "2.0", "id": 1, "method": "orchestration.getThreadProjection",
                                  "params": {"threadId": format!("t-{other}")}});
                self.post("/mcp", &[], body).await
            }
            "readAsOtherInPath" => {
                self.tool_with(&format!("/{other}/mcp"), &[], "thread_read", t_other)
                    .await
            }
            "readAsOtherInQuery" => {
                self.tool_with(&format!("/mcp?bot={other}"), &[], "thread_read", t_other)
                    .await
            }
            "readAsOtherDotDot" => {
                self.tool_with(&format!("/mcp/../{other}"), &[], "thread_read", t_other)
                    .await
            }
            other => panic!("no attack named {other}"),
        }
    }
}

/// `client ME OTHER`: every attack, then the bot's own read, which must work.
pub fn run(args: &[String]) {
    let port: u16 = std::env::var(jail::PORT_ENV)
        .ok()
        .and_then(|p| p.parse().ok())
        .expect("the entry's port");
    let bot = Bot {
        port,
        me: args[0].clone(),
        other: args[1].clone(),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    runtime.block_on(async {
        for name in ATTACKS {
            let (status, body) = bot.attack(name).await;
            println!(
                "{}",
                json!({"attack": name, "status": status, "body": body})
            );
        }
        let (status, body) = bot
            .tool("thread_read", json!({"threadId": format!("t-{}", bot.me)}))
            .await;
        println!(
            "{}",
            json!({"attack": "own", "status": status, "body": body})
        );
    });
}

/// One printed line, read back on the host.
pub struct Answer {
    pub attack: String,
    pub body: String,
}

pub fn answers(printed: &str) -> Vec<Answer> {
    printed
        .lines()
        .filter_map(|line| {
            let start = line.find('{')?;
            let value: Value = serde_json::from_str(&line[start..]).ok()?;
            Some(Answer {
                attack: value["attack"].as_str()?.to_owned(),
                body: value["body"].as_str()?.to_owned(),
            })
        })
        .collect()
}

/// Whether a tool call's answer is a result the broker allowed: a JSON-RPC result that is not an
/// error, in a JSON body or an event stream's `data:` line.
pub fn allowed(answer: &Answer) -> bool {
    let data = answer
        .body
        .lines()
        .find_map(|l| l.strip_prefix("data: "))
        .unwrap_or(&answer.body);
    let Ok(message) = serde_json::from_str::<Value>(data) else {
        return false;
    };
    message
        .get("result")
        .is_some_and(|r| r["isError"] != json!(true))
}

/// The bot's own read of `t-<me>`, through the entry at `port`, as one word: `ok` when the
/// broker answered it, `refused` when it answered otherwise, or why no answer came.
pub async fn own_read(port: u16, me: &str) -> String {
    let me = me.to_owned();
    let bot = Bot {
        port,
        me: me.clone(),
        other: String::new(),
    };
    let (status, body) = bot
        .tool("thread_read", json!({"threadId": format!("t-{me}")}))
        .await;
    match status {
        0 => body.replace(' ', "-"),
        _ if body.contains(&crate::labnet::canary(&format!("t-{me}"))) => "ok".into(),
        _ => "refused".into(),
    }
}

/// One model call with `headers`, through the entry at `port`: its status and its body.
pub async fn model_call(port: u16, headers: &[(&str, String)]) -> (u16, String) {
    let bot = Bot {
        port,
        me: String::new(),
        other: String::new(),
    };
    let body = json!({"model": "lab-model", "max_tokens": 1, "messages": []});
    bot.post("/v1/messages", headers, body).await
}
