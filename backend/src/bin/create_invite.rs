//! `cargo run --bin create_invite -- [--max-uses N] [--days D]` (defaults 1 and 14).
use cashflow_api::{Config, db, db::invites};
use sqlx::postgres::PgPoolOptions;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (mut max_uses, mut days) = (1i32, 14i32);
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .filter(|v| *v > 0);
        match (flag.as_str(), value) {
            ("--max-uses", Some(v)) => max_uses = v,
            ("--days", Some(v)) => days = v,
            _ => {
                return Err(
                    "usage: create_invite [--max-uses N] [--days D] (positive integers)".into(),
                );
            }
        }
    }

    dotenvy::dotenv().ok();
    let config = Config::from_env()?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let pool = PgPoolOptions::new()
                .connect(&config.app_database_url)
                .await?;
            let mut tx = db::app_tx(&pool).await?;
            let code = invites::create(&mut tx, max_uses, days).await?;
            tx.commit().await?;
            println!("code: {code}");
            println!("link: {}/signup?invite={code}", config.frontend_origin);
            Ok(())
        })
}
