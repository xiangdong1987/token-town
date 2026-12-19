//! Token Town 本地 MCP 适配器：让玩家自己的 AI 客户端（Claude Code 等）经 stdio 读取世界、提交提案。
//!
//! - 只调用 town-server 的公开接口，不连数据库，不能确认或拒绝提案（只有玩家本人能在网页上确认）。
//! - 令牌只存在系统钥匙串里，不进 AI 客户端配置、不进提示词、不打印。
//! - 游戏服务端从不调用模型；模型由玩家自己的客户端运行。

pub mod token;

pub use town_tools::{client, tools};

/// 默认服务器地址（本地 `just dev`）。
pub const DEFAULT_SERVER: &str = "http://127.0.0.1:8080";
/// 覆盖服务器地址的环境变量。
pub const SERVER_ENV: &str = "TOWN_SERVER_URL";
