use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use town_core::island::ActionError;

/// 接口错误：{ code, message, index }，个别错误另带附加字段。code 稳定，message 给人看。
#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub index: Option<usize>,
    /// 并入响应体的附加字段（JSON 对象）。
    pub extra: Option<Value>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        ApiError {
            status,
            code,
            message: message.into(),
            index: None,
            extra: None,
        }
    }

    pub fn unauthorized() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "UNAUTHORIZED",
            "请先用邀请链接登录",
        )
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "BAD_REQUEST", message)
    }

    pub fn island_not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "ISLAND_NOT_FOUND", "找不到这座岛")
    }

    pub fn not_owner() -> Self {
        Self::new(StatusCode::FORBIDDEN, "NOT_OWNER", "只有岛主可以建造和经营")
    }

    pub fn not_member() -> Self {
        Self::new(StatusCode::FORBIDDEN, "NOT_MEMBER", "请先入驻")
    }
}

impl From<ActionError> for ApiError {
    fn from(e: ActionError) -> Self {
        ApiError {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: e.error.code(),
            message: e.error.to_string(),
            index: e.index,
            extra: None,
        }
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        eprintln!("database error: {e}");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            "服务暂时不可用",
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body = json!({ "code": self.code, "message": self.message, "index": self.index });
        if let (Some(body), Some(Value::Object(extra))) = (body.as_object_mut(), self.extra) {
            body.extend(extra);
        }
        (self.status, Json(body)).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
