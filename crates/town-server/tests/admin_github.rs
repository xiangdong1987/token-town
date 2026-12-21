//! 运营后台的 GitHub 登录：命令行绑定、回调签票据、凭票据加验证码登录。

mod common;

use axum::http::StatusCode;
use common::*;
use town_server::admin::{AccountError, Role, create_admin, link_github, unlink_github};

async fn github_id(env: &Env, name: &str) -> Option<i64> {
    sqlx::query_scalar("SELECT github_id FROM admin_users WHERE username = $1")
        .bind(name)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "需要 PostgreSQL"]
async fn link_github_binds_by_id_and_rejects_duplicates() {
    let env = setup().await;
    create_admin(&env.pool, "ops", Role::Operator)
        .await
        .unwrap();
    create_admin(&env.pool, "ops2", Role::Viewer).await.unwrap();

    link_github(&env.pool, "ops", 42, "octo").await.unwrap();
    assert_eq!(github_id(&env, "ops").await, Some(42));
    // 重复绑同一个账号算成功
    link_github(&env.pool, "ops", 42, "octo").await.unwrap();

    let e = link_github(&env.pool, "ops2", 42, "octo")
        .await
        .unwrap_err();
    assert!(matches!(e, AccountError::GithubTaken), "{e}");
    assert_eq!(github_id(&env, "ops2").await, None);

    let e = link_github(&env.pool, "nobody", 7, "x").await.unwrap_err();
    assert!(matches!(e, AccountError::NotFound), "{e}");

    unlink_github(&env.pool, "ops").await.unwrap();
    assert_eq!(github_id(&env, "ops").await, None);
    assert!(matches!(
        unlink_github(&env.pool, "nobody").await.unwrap_err(),
        AccountError::NotFound
    ));
    cleanup(env).await;
}

#[tokio::test]
async fn lookup_user_reads_public_profile() {
    let gh = FakeGithub::start().await;
    gh.profile(42, "octo");
    assert_eq!(
        town_server::lookup_github_user(&gh.base, "octo")
            .await
            .unwrap(),
        (42, "octo".to_owned())
    );
    assert!(
        town_server::lookup_github_user(&gh.base, "ghost")
            .await
            .is_err()
    );
    // 不合法的用户名不发请求
    assert!(
        town_server::lookup_github_user(&gh.base, "../user")
            .await
            .is_err()
    );
    assert!(town_server::lookup_github_user(&gh.base, "").await.is_err());
}
