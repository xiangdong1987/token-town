//! Token Town 的 MCP 工具与游戏服务器 HTTP 客户端。
//!
//! 本地 stdio 适配器（`town-mcp`）与服务端的远程 MCP 端点共用这里的工具：
//! 固定令牌模式读钥匙串里的令牌，按请求模式从每个 HTTP 请求的 `Authorization` 头取令牌。
//! 本 crate 不依赖钥匙串，也不碰标准输入输出。

pub mod artifact;
pub mod client;
pub mod token;
pub mod tools;
pub mod wonder;
