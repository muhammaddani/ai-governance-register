mod auth;
mod store;
mod web;

use std::{env, fs::File, io::Read, path::PathBuf};

use ai_governance_register::{
    audit,
    model::{AuditBundle, Role},
};
use anyhow::{Context, Result, bail};
use auth::User;
use store::Store;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("demo") if args.len() == 1 => serve(true).await,
        Some("serve") if args.len() == 1 => serve(false).await,
        Some("verify-audit") if args.len() == 2 => verify_audit(&args[1]),
        Some("add-user") if args.len() == 4 => {
            let role = match args[2].as_str() {
                "requester" => Role::Requester,
                "reviewer" => Role::Reviewer,
                "auditor" => Role::Auditor,
                _ => bail!("Peran yang didukung: requester, reviewer, auditor."),
            };
            let password = env::var("AI_REGISTER_PASSWORD")
                .context("Atur AI_REGISTER_PASSWORD sebelum menambahkan akun.")?;
            let user = User::new(&args[1], &args[3], role, &password)?;
            Store::open(&database_path(false))?.add_user(&user)?;
            println!("Akun {} dibuat.", user.actor.username);
            Ok(())
        }
        _ => {
            println!(
                "AI Governance Register\n\n  cargo run -- demo\n  cargo run -- serve\n  cargo run -- add-user <username> <requester|reviewer|auditor> <nama>\n  cargo run -- verify-audit <file.json>"
            );
            Ok(())
        }
    }
}

fn verify_audit(path: &str) -> Result<()> {
    const MAX_BYTES: u64 = 16 * 1024 * 1024;
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "Berkas audit melebihi 16 MB."
    );
    let bundle: AuditBundle =
        serde_json::from_slice(&bytes).context("Berkas audit JSON tidak valid")?;
    let report = audit::verify(&bundle)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn database_path(demo: bool) -> PathBuf {
    env::var_os("AI_REGISTER_DB")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(if demo {
                "data/demo.redb"
            } else {
                "data/register.redb"
            })
        })
}

async fn serve(demo: bool) -> Result<()> {
    let path = database_path(demo);
    let store = Store::open(&path)?;
    if demo {
        store.seed_demo()?;
    }
    let port = env::var("AI_REGISTER_PORT")
        .unwrap_or_else(|_| "3085".to_owned())
        .parse::<u16>()
        .context("AI_REGISTER_PORT must be a port number")?;
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    println!("Local: http://{}", listener.local_addr()?);
    axum::serve(listener, web::router(store, demo)).await?;
    Ok(())
}
