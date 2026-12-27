mod auth;
mod origin;
mod store;
mod web;

use std::{
    env,
    fs::File,
    io::{self, Read},
    net::IpAddr,
    path::PathBuf,
};

use ai_governance_register::{
    audit,
    model::{AuditBundle, Role},
};
use anyhow::{Context, Result, bail};
use auth::User;
use origin::Origin;
use store::Store;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("demo") if args.len() == 1 => serve(true).await,
        Some("serve") if args.len() == 1 => serve(false).await,
        Some("verify-audit") if args.len() == 2 => verify_audit(&args[1]),
        Some("add-user")
            if args.len() == 4 || (args.len() == 5 && args[4] == "--password-stdin") =>
        {
            let role = match args[2].as_str() {
                "requester" => Role::Requester,
                "reviewer" => Role::Reviewer,
                "auditor" => Role::Auditor,
                _ => bail!("Peran yang didukung: requester, reviewer, auditor."),
            };
            let password = read_password(args.len() == 5)?;
            let user = User::new(&args[1], &args[3], role, &password)?;
            Store::open(&database_path(false))?.add_user(&user)?;
            println!("Akun {} dibuat.", user.actor.username);
            Ok(())
        }
        Some("set-password")
            if args.len() == 2 || (args.len() == 3 && args[2] == "--password-stdin") =>
        {
            let password = read_password(args.len() == 3)?;
            Store::open(&database_path(false))?.set_password(&args[1], &password)?;
            println!("Kata sandi akun {} diubah.", args[1]);
            Ok(())
        }
        _ => {
            println!(
                "AI Governance Register\n\n  cargo run -- demo\n  cargo run -- serve\n  cargo run -- add-user <username> <requester|reviewer|auditor> <nama> [--password-stdin]\n  cargo run -- set-password <username> [--password-stdin]\n  cargo run -- verify-audit <file.json>"
            );
            Ok(())
        }
    }
}

fn read_password(from_stdin: bool) -> Result<String> {
    if !from_stdin {
        return env::var("AI_REGISTER_PASSWORD")
            .context("Gunakan --password-stdin atau atur AI_REGISTER_PASSWORD.");
    }
    let mut input = String::new();
    io::stdin().take(259).read_to_string(&mut input)?;
    let line = input.strip_suffix('\n').unwrap_or(&input);
    let line = line.strip_suffix('\r').unwrap_or(line);
    anyhow::ensure!(
        !line.contains(['\n', '\r']) && line.len() <= 256,
        "Kirim satu kata sandi melalui stdin."
    );
    Ok(line.to_owned())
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
    let bind: IpAddr = env::var("AI_REGISTER_HOST")
        .unwrap_or_else(|_| "127.0.0.1".to_owned())
        .parse()
        .context("AI_REGISTER_HOST must be an IP address")?;
    anyhow::ensure!(
        !demo || bind.is_loopback(),
        "The native demo may only bind to loopback."
    );
    let port = env::var("AI_REGISTER_PORT")
        .unwrap_or_else(|_| "3085".to_owned())
        .parse::<u16>()
        .context("AI_REGISTER_PORT must be a port number")?;
    let listener = TcpListener::bind((bind, port)).await?;
    let address = listener.local_addr()?;
    let origin = match env::var("AI_REGISTER_ORIGIN") {
        Ok(value) => Origin::parse(&value)?,
        Err(env::VarError::NotPresent) if bind.is_loopback() => {
            Origin::parse(&format!("http://{address}"))?
        }
        Err(error) => return Err(error).context("Set AI_REGISTER_ORIGIN for a non-loopback bind"),
    };
    anyhow::ensure!(
        !demo || origin.is_local(),
        "The native demo may only use a loopback origin."
    );
    let store = Store::open(&database_path(demo))?;
    if demo {
        store.seed_demo()?;
    }
    println!("Local: http://{address}");
    axum::serve(listener, web::router(store, demo, origin)?)
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut terminate = signal(SignalKind::terminate()).expect("register SIGTERM listener");
        tokio::select! {
            _ = terminate.recv() => {},
            _ = tokio::signal::ctrl_c() => {},
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}
