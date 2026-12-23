//! 远程 MCP 端点 `/mcp`：在 127.0.0.1 随机端口真实启动 town-server，用 rmcp 的 Streamable HTTP
//! 客户端连接，令牌走完整的 OAuth 授权流程拿到。
//!
//! 需要 PostgreSQL，运行方式同 m1.rs。

mod common;

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use common::*;
use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::transport::streamable_http_client::{
    StreamableHttpClientTransport, StreamableHttpClientTransportConfig,
};
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};

/// 最小的 initialize 请求：只用来检查外层的 Origin / 鉴权 / Host 判定。
fn initialize_body() -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "raw-test", "version": "1"},
        },
    })
}

fn http() -> reqwest::Client {
    town_tools::client::install_tls_provider();
    reqwest::Client::new()
}

/// 直接用 HTTP 打 `/mcp`。`headers` 原样加到请求上。返回（状态码, 响应头, 响应体文本）。
async fn raw(
    base: &str,
    method: reqwest::Method,
    headers: &[(&str, &str)],
) -> (u16, reqwest::header::HeaderMap, String) {
    let mut req = http()
        .request(method.clone(), format!("{base}/mcp"))
        .header("Accept", "application/json, text/event-stream");
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    if method == reqwest::Method::POST {
        req = req.json(&initialize_body());
    }
    let res = req.send().await.unwrap();
    let status = res.status().as_u16();
    let headers = res.headers().clone();
    (status, headers, res.text().await.unwrap())
}

async fn post(base: &str, headers: &[(&str, &str)]) -> (u16, reqwest::header::HeaderMap, String) {
    raw(base, reqwest::Method::POST, headers).await
}

/// 玩家阿橘入驻，并经 OAuth 授权给 AI 一个 `scope` 范围的连接，返回（会话 cookie, 访问令牌）。
async fn authorized(env: &Env, scope: &str) -> (String, String) {
    let cookie = join(env, "阿橘").await;
    let r = settle(env, &cookie, "settle").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let client = register_client(env, REDIRECT).await;
    let t = connect(env, &cookie, &client, scope).await;
    (cookie, tok(&t, "access_token"))
}

async fn mcp_client(base: &str, token: &str) -> RunningService<RoleClient, ()> {
    let transport = StreamableHttpClientTransport::with_client(
        http(),
        StreamableHttpClientTransportConfig::with_uri(format!("{base}/mcp")).auth_header(token),
    );
    ().serve(transport).await.expect("连接远程 MCP")
}

/// 调一个工具，返回（是否工具错误, 解析后的 JSON, 原文）。
async fn call_tool(
    mcp: &RunningService<RoleClient, ()>,
    name: &str,
    args: Value,
) -> (bool, Value, String) {
    let mut params = CallToolRequestParams::new(name.to_owned());
    if let Value::Object(map) = args {
        params = params.with_arguments(map);
    }
    let result = mcp.call_tool(params).await.unwrap();
    let text = result
        .content
        .first()
        .and_then(|c| c.as_text())
        .map(|t| t.text.clone())
        .expect("文本内容");
    let parsed = serde_json::from_str(&text).unwrap_or(Value::Null);
    (result.is_error == Some(true), parsed, text)
}

async fn call_ok(mcp: &RunningService<RoleClient, ()>, name: &str, args: Value) -> Value {
    let (is_error, body, text) = call_tool(mcp, name, args).await;
    assert!(!is_error, "{name}: {text}");
    body["data"].clone()
}

fn assert_invalid_token(
    served: &Served,
    status: u16,
    headers: &reqwest::header::HeaderMap,
    body: &str,
) {
    assert_eq!(status, 401, "{body}");
    assert_eq!(
        headers["www-authenticate"],
        format!(
            "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource/mcp\"",
            served.base
        )
    );
    let body: Value = serde_json::from_str(body).unwrap();
    assert_eq!(body, json!({"error": "invalid_token"}));
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn mcp_without_token_is_401_with_resource_metadata() {
    let served = setup_served(None).await;
    for method in [
        reqwest::Method::POST,
        reqwest::Method::GET,
        reqwest::Method::DELETE,
    ] {
        let (status, headers, body) = raw(&served.base, method, &[]).await;
        assert_invalid_token(&served, status, &headers, &body);
    }
    // 令牌无效、方案不对同样 401。
    for auth in [
        "Bearer tt_0000000000000000000000000000000000000000000000000000000000000000",
        "Bearer nonsense",
        "Basic YWJjOmRlZg==",
    ] {
        let (status, headers, body) = post(&served.base, &[("Authorization", auth)]).await;
        assert_invalid_token(&served, status, &headers, &body);
    }
    cleanup_served(served).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn mcp_ignores_session_cookie() {
    let served = setup_served(None).await;
    let cookie = join(&served.env, "阿橘").await;
    // 会话 cookie 本身有效。
    me(&served.env, &cookie).await;
    let (status, headers, body) = post(&served.base, &[("Cookie", &cookie)]).await;
    assert_invalid_token(&served, status, &headers, &body);
    cleanup_served(served).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn mcp_rejects_foreign_origin() {
    let served = setup_served(None).await;
    let (_, access) = authorized(&served.env, "propose").await;
    let bearer = format!("Bearer {access}");
    for origin in ["https://evil.example", "null", "http://127.0.0.1:1"] {
        let (status, _, body) = post(
            &served.base,
            &[("Authorization", &bearer), ("Origin", origin)],
        )
        .await;
        assert_eq!(status, 403, "{origin}: {body}");
    }
    // 先查 Origin：没有令牌也是 403。
    let (status, _, _) = post(&served.base, &[("Origin", "https://evil.example")]).await;
    assert_eq!(status, 403);
    // Origin 等于对外地址、或不带 Origin：通过。
    for headers in [
        vec![
            ("Authorization", bearer.as_str()),
            ("Origin", served.base.as_str()),
        ],
        vec![("Authorization", bearer.as_str())],
    ] {
        let (status, _, body) = post(&served.base, &headers).await;
        assert_eq!(status, 200, "{headers:?}: {body}");
        let reply: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(reply["result"]["serverInfo"]["name"], "town-mcp", "{body}");
    }
    cleanup_served(served).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn mcp_accepts_public_host() {
    let served = setup_served(Some("https://town.example.com")).await;
    let (_, access) = authorized(&served.env, "propose").await;
    let bearer = format!("Bearer {access}");
    // 反向代理把对外主机名原样转过来。
    let (status, _, body) = post(
        &served.base,
        &[
            ("Authorization", &bearer),
            ("Host", "town.example.com"),
            ("Origin", "https://town.example.com"),
        ],
    )
    .await;
    assert_eq!(status, 200, "{body}");
    // 401 里的资源元数据地址由对外地址推出。
    let (status, headers, _) = post(&served.base, &[("Host", "town.example.com")]).await;
    assert_eq!(status, 401);
    assert_eq!(
        headers["www-authenticate"],
        "Bearer resource_metadata=\"https://town.example.com/.well-known/oauth-protected-resource/mcp\""
    );
    // 其他主机名仍被拒（防 DNS 重绑定）。
    let (status, _, body) = post(
        &served.base,
        &[("Authorization", &bearer), ("Host", "evil.example")],
    )
    .await;
    assert_eq!(status, 403, "{body}");
    cleanup_served(served).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn mcp_tools_match_local_and_work() {
    let served = setup_served(None).await;
    let env = &served.env;
    let (cookie, access) = authorized(env, "propose").await;
    let mcp = mcp_client(&served.base, &access).await;

    // 与本地 stdio 版（同一份 town-tools，固定令牌）的工具定义完全一致，且没有确认 / 拒绝。
    let remote = mcp.list_all_tools().await.unwrap();
    let local_client = town_tools::client::TownClient::new(
        &served.base,
        Arc::new(town_tools::token::StaticToken::new(access.clone())),
    )
    .unwrap();
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let local_server = tokio::spawn(async move {
        town_tools::tools::TownTools::new(local_client)
            .serve(server_io)
            .await
            .unwrap()
            .waiting()
            .await
            .unwrap();
    });
    let local = ().serve(client_io).await.unwrap();
    let local_tools = local.list_all_tools().await.unwrap();
    assert_eq!(
        serde_json::to_value(&remote).unwrap(),
        serde_json::to_value(&local_tools).unwrap()
    );
    let mut names: Vec<String> = remote.iter().map(|t| t.name.to_string()).collect();
    names.sort();
    assert_eq!(
        names,
        [
            "get_asset_guide",
            "get_chronicle",
            "get_island",
            "get_island_artifact",
            "get_island_history",
            "get_me",
            "get_proposal",
            "get_wonder_guide",
            "list_islands",
            "propose_actions",
            "propose_artifact",
            "propose_buy",
            "propose_note",
            "propose_redesign",
            "propose_wonder",
            "validate_asset",
            "validate_wonder",
        ]
    );
    assert!(
        names
            .iter()
            .all(|n| !n.contains("confirm") && !n.contains("reject"))
    );
    assert_eq!(
        mcp.peer_info().unwrap().instructions,
        local.peer_info().unwrap().instructions
    );
    local.cancel().await.unwrap();
    local_server.abort();

    // get_me：昵称包成外部文字。
    let me_data = call_ok(&mcp, "get_me", json!({})).await;
    assert_eq!(
        me_data["player"]["nickname"],
        json!({"externalText": "阿橘"})
    );
    let island_id = me_data["member"]["islandId"].as_i64().unwrap();
    let version = island(env, &cookie, &json!(island_id)).await["version"]
        .as_i64()
        .unwrap();

    // propose_actions：只得到待确认提案。
    let proposal = call_ok(
        &mcp,
        "propose_actions",
        json!({
            "islandId": island_id,
            "expectedVersion": version,
            "maxSpend": 100,
            "actions": [{"type": "build", "kind": "home", "x": 6, "y": 9}],
        }),
    )
    .await;
    assert_eq!(proposal["status"], "pending", "{proposal}");
    let id = proposal["id"].as_i64().unwrap();
    let digest = proposal["digest"].as_str().unwrap();

    // 玩家在网页确认后，get_proposal 显示已执行。
    let r = call(
        &env.app,
        Method::POST,
        &format!("/api/v1/proposals/{id}/confirm"),
        Some(&cookie),
        None,
        Some(json!({"digest": digest})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let after = call_ok(&mcp, "get_proposal", json!({"proposalId": id})).await;
    assert_eq!(after["status"], "confirmed", "{after}");

    // propose_redesign 也用本次请求的 Bearer：只得到待确认提案。
    let version = island(env, &cookie, &json!(island_id)).await["version"]
        .as_i64()
        .unwrap();
    let redesign = call_ok(
        &mcp,
        "propose_redesign",
        json!({
            "islandId": island_id,
            "expectedVersion": version,
            "edit": {"type": "rename", "target": "town", "name": "风车镇"},
        }),
    )
    .await;
    assert_eq!(redesign["status"], "pending", "{redesign}");

    // 工作室：两种传输共享工具。AI 只能取得展位摘要，不能读回正文。
    let v = island(env, &cookie, &json!(island_id)).await["version"]
        .as_i64()
        .unwrap();
    let r = apply(
        env,
        &cookie,
        "studio-build",
        &json!(island_id),
        v,
        json!([{"type":"build","kind":"studio","x":7,"y":9}]),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let version = island(env, &cookie, &json!(island_id)).await["version"].clone();
    let args = json!({"islandId":island_id});
    let slot = call_ok(&mcp, "get_island_artifact", args.clone()).await;
    assert_eq!(slot["revision"], 0);
    let proposal = call_ok(
        &mcp,
        "propose_artifact",
        json!({
            "islandId":island_id,"expectedVersion":version,"expectedRevision":0,
            "title":"潮汐表","description":"岛民手记","format":"markdown","content":"# 今晚涨潮"
        }),
    )
    .await;
    assert_eq!(proposal["status"], "pending", "{proposal}");
    assert!(!proposal.to_string().contains("今晚涨潮"));
    let id = proposal["id"].as_i64().unwrap();
    let pending = call_ok(&mcp, "get_proposal", json!({"proposalId":id})).await;
    assert!(!pending.to_string().contains("今晚涨潮"));
    let r = call(
        &env.app,
        Method::POST,
        &format!("/api/v1/proposals/{id}/confirm"),
        Some(&cookie),
        None,
        Some(json!({"digest":proposal["digest"]})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let slot = call_ok(&mcp, "get_island_artifact", args).await;
    assert_eq!(slot["revision"], 1);
    assert!(!slot.to_string().contains("今晚涨潮"));

    mcp.cancel().await.unwrap();
    cleanup_served(served).await;
}

/// 一张合法图标：中间 10×10 色块，四角透明。
fn icon_png() -> Vec<u8> {
    let (w, h) = (32u32, 32u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 10..20 {
        for x in 10..20 {
            let i = ((y * w + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&[0x6b, 0x3a, 0x22, 255]);
        }
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(&rgba).unwrap();
    writer.finish().unwrap();
    out
}

/// 素材工具在服务端本地计算：只读授权也能用，得到与直接调用校验模块相同的报告和预览图。
#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn mcp_validate_asset_works_with_read_token() {
    use base64::Engine as _;
    let served = setup_served(None).await;
    let (_, access) = authorized(&served.env, "read").await;
    let mcp = mcp_client(&served.base, &access).await;

    let png = icon_png();
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
    let params = CallToolRequestParams::new("validate_asset".to_owned()).with_arguments(
        json!({"kind": "icon", "pngBase64": b64})
            .as_object()
            .unwrap()
            .clone(),
    );
    let result = mcp.call_tool(params).await.unwrap();
    assert_ne!(result.is_error, Some(true));
    assert_eq!(result.content.len(), 2);
    let report: Value = serde_json::from_str(&result.content[0].as_text().unwrap().text).unwrap();
    let expected = town_assets::validate(town_assets::AssetKind::Icon, &png, None).to_json();
    assert_eq!(report, expected);
    assert_eq!(report["passed"], true, "{report}");
    assert_eq!(result.content[1].as_image().unwrap().mime_type, "image/png");

    let (is_error, body, text) = call_tool(
        &mcp,
        "validate_asset",
        json!({"kind": "icon", "pngBase64": "!!"}),
    )
    .await;
    assert!(is_error, "{text}");
    assert_eq!(body["error"]["code"], "INVALID_ASSET_INPUT");

    let guide = mcp
        .call_tool(CallToolRequestParams::new("get_asset_guide".to_owned()))
        .await
        .unwrap();
    assert!(guide.content[0].as_text().unwrap().text.contains("32 × 48"));
    mcp.cancel().await.unwrap();
    cleanup_served(served).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn mcp_read_token_cannot_propose() {
    let served = setup_served(None).await;
    let (_, access) = authorized(&served.env, "read").await;
    let mcp = mcp_client(&served.base, &access).await;
    // 读还能读。
    call_ok(&mcp, "get_me", json!({})).await;
    let (is_error, body, text) = call_tool(
        &mcp,
        "propose_note",
        json!({"islandId": 1, "aboutSeq": 1, "text": "开张啦"}),
    )
    .await;
    assert!(is_error, "{text}");
    // 范围检查只在 REST 里做一处：服务器的错误码原样返回（与本地 town-mcp 相同）。
    assert_eq!(body["error"]["code"], "AGENT_SCOPE", "{text}");
    let (is_error, body, text) = call_tool(
        &mcp,
        "propose_actions",
        json!({
            "islandId": 1,
            "expectedVersion": 1,
            "maxSpend": 100,
            "actions": [{"type": "build", "kind": "home", "x": 6, "y": 9}],
        }),
    )
    .await;
    assert!(is_error, "{text}");
    assert_eq!(body["error"]["code"], "AGENT_SCOPE", "{text}");
    mcp.cancel().await.unwrap();
    cleanup_served(served).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn mcp_revoked_token_is_401() {
    let served = setup_served(None).await;
    let env = &served.env;
    let (cookie, access) = authorized(env, "propose").await;
    let bearer = format!("Bearer {access}");
    let (status, _, body) = post(&served.base, &[("Authorization", &bearer)]).await;
    assert_eq!(status, 200, "{body}");

    let grants = call(
        &env.app,
        Method::GET,
        "/api/v1/agent-grants",
        Some(&cookie),
        None,
        None,
    )
    .await;
    let grant_id = grants.body["items"][0]["id"].as_i64().unwrap();
    let r = call(
        &env.app,
        Method::POST,
        &format!("/api/v1/agent-grants/{grant_id}/revoke"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    let (status, headers, body) = post(&served.base, &[("Authorization", &bearer)]).await;
    assert_invalid_token(&served, status, &headers, &body);
    cleanup_served(served).await;
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn mcp_without_self_url_is_503() {
    // setup() 不启动监听，self_url 为 None。
    let env = setup().await;
    let cookie = join(&env, "阿橘").await;
    let client = register_client(&env, REDIRECT).await;
    let access = tok(
        &connect(&env, &cookie, &client, "propose").await,
        "access_token",
    );
    let r = call_auth(
        &env.app,
        Method::POST,
        "/mcp",
        &format!("Bearer {access}"),
        None,
        Some(initialize_body()),
    )
    .await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE, "{}", r.body);
    cleanup(env).await;
}
