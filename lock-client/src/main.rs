//! A command-line phone for testing the lock's Bluetooth service.

mod attacks;
mod bluetooth;
mod link;
mod phone;
mod relay;
#[cfg(test)]
mod simulator;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use smart_lock_core::access::crypto::PairingCode;
use tokio::time::Instant;

use bluetooth::Bluetooth;
use link::{Air, Link};
use phone::{Client, Phone};
use relay::Relay;

const HELP: &str = "\
A test phone for the Smart Lock.

  pair <code>          Pair with a setup code or an invite
  status               Show the lock's position
  lock, unlock         Move the lock
  watch                Show the lock's news for 50 seconds
  phones               List the phones (owners only, like the rest below)
  invite owner|member  Make an invite for one phone, good for 10 minutes
  rename <id> <name>   Rename a phone
  remove <id>          Remove a phone
  setup-code           Replace the setup code
  logs                 Show what happened to the lock
  time                 Measure 10 connections
  attack               Try to get in without permission. Never moves the lock

Options:
  --as <phone>    Act as another test phone. The default is \"mac\"
  --name <name>   This phone's name on the lock, when pairing
  --lock <name>   Use the lock with this Bluetooth name
  --via <address> Use a lock in the emulator, through its bridge

Test phones are saved in ~/.smart-lock-client without protection.";

struct Options {
    phone: String,
    name: Option<String>,
    lock: Option<String>,
    via: Option<String>,
    words: Vec<String>,
}

fn options(args: impl Iterator<Item = String>) -> Result<Options> {
    let mut args = args;
    let mut options = Options {
        phone: "mac".into(),
        name: None,
        lock: None,
        via: None,
        words: Vec::new(),
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        // Anything else is a word: a phone's id can start with a dash.
        match arg.as_str() {
            "--as" => options.phone = value()?,
            "--name" => options.name = Some(value()?),
            "--lock" => options.lock = Some(value()?),
            "--via" => options.via = Some(value()?),
            "--help" => options.words = vec!["help".into()],
            _ => options.words.push(arg),
        }
    }
    let simple = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if options.phone.is_empty() || !options.phone.chars().all(simple) {
        bail!("--as takes letters, digits, - and _");
    }
    Ok(options)
}

/// The way to the lock.
enum Way {
    Bluetooth(Bluetooth),
    Relay(Relay),
}

impl Way {
    async fn find(options: &Options) -> Result<Self> {
        Ok(match &options.via {
            Some(address) => Way::Relay(Relay(address.clone())),
            None => Way::Bluetooth(Bluetooth::find(options.lock.as_deref()).await?),
        })
    }
}

impl Air for Way {
    async fn connect(&self) -> Result<Link> {
        match self {
            Way::Bluetooth(way) => way.connect().await,
            Way::Relay(way) => way.connect().await,
        }
    }
}

fn show_status(status: &Value) {
    let text = |key: &str| status[key].as_str().unwrap_or("?").replace('_', " ");
    println!("The lock is {}. You are {}.", text("lock"), text("role"));
    if status["measured"] == false {
        println!("Its position is assumed, not measured.");
    }
    if status["jammed"] == true {
        println!("The last movement was not confirmed.");
    }
    for phone in status["new_phones"].as_array().into_iter().flatten() {
        println!("New phone, added with the setup code: {}", phone["name"]);
    }
    if status["keys_protected"] == false {
        println!("Development lock: its stored keys are not protected.");
    }
}

async fn run_client(client: &mut Client, words: &[&str]) -> Result<()> {
    match words {
        ["status"] => show_status(&client.status),
        ["lock"] => {
            client.request(json!({"cmd": "Lock"})).await?;
            client.wait_for("locked").await?;
            println!("Locked.");
        }
        ["unlock"] => {
            client.unlock().await?;
            client.wait_for("unlocked").await?;
            println!("Unlocked.");
        }
        ["watch"] => {
            show_status(&client.status);
            let end = Instant::now() + Duration::from_secs(50);
            while let Some(left) = end.checked_duration_since(Instant::now()) {
                if let Some(status) = client.news(left).await? {
                    show_status(&status);
                }
            }
        }
        ["phones"] => {
            let answer = client.request(json!({"cmd": "Phones"})).await?;
            for phone in answer["phones"].as_array().into_iter().flatten() {
                let text = |key: &str| phone[key].as_str().unwrap_or("?");
                println!(
                    "{}  {:6}  {:7}  {}",
                    text("id"),
                    text("role"),
                    text("platform"),
                    text("name")
                );
            }
        }
        ["invite", role @ ("owner" | "member")] => {
            let answer = client
                .request(json!({"cmd": "Invite", "role": role}))
                .await?;
            println!("{}", answer["code"].as_str().unwrap_or("?"));
        }
        ["rename", id, name] => {
            client
                .request(json!({"cmd": "Rename", "id": id, "name": name}))
                .await?;
            println!("Renamed.");
        }
        ["remove", id] => {
            client.request(json!({"cmd": "Remove", "id": id})).await?;
            println!("Removed.");
        }
        ["setup-code"] => {
            let answer = client.request(json!({"cmd": "NewSetupCode"})).await?;
            println!("The old setup code no longer works. The new one is:");
            println!("{}", answer["code"].as_str().unwrap_or("?"));
        }
        ["logs"] => {
            let answer = client.request(json!({"cmd": "GetLogs"})).await?;
            for line in answer["lines"].as_array().into_iter().flatten() {
                println!("{}", line.as_str().unwrap_or("?"));
            }
        }
        _ => bail!("unknown command. Try: help"),
    }
    Ok(())
}

async fn measure(air: &impl Air, phone: &Phone) -> Result<()> {
    let mut times = Vec::new();
    for round in 1..=10 {
        let start = Instant::now();
        let client = phone.connect(air).await?;
        let took = start.elapsed();
        client.close().await;
        println!("{round:2}: {:.2} s", took.as_secs_f32());
        times.push(took);
    }
    times.sort();
    println!(
        "Median {:.2} s, slowest {:.2} s, from connecting to the first status.",
        times[times.len() / 2].as_secs_f32(),
        times[times.len() - 1].as_secs_f32()
    );
    Ok(())
}

/// Returns whether everything went as it should.
async fn run() -> Result<bool> {
    let options = options(std::env::args().skip(1))?;
    let words: Vec<&str> = options.words.iter().map(String::as_str).collect();
    if matches!(words[..], [] | ["help"]) {
        println!("{HELP}");
        return Ok(true);
    }
    let home = std::env::home_dir().context("no home folder")?;
    let path: PathBuf = home
        .join(".smart-lock-client")
        .join(format!("{}.json", options.phone));
    let saved = Phone::load(&path)?;

    if let ["pair", code] = words[..] {
        let code = PairingCode::from_text(code).context("this isn't a setup code or an invite")?;
        // Saved first, so that a second try after a failure uses the same keys.
        let mut phone = saved.unwrap_or_else(Phone::new);
        phone.save(&path)?;
        let air = Way::find(&options).await?;
        let name = options.name.as_deref().unwrap_or(&options.phone);
        let mut client = phone.pair(&air, &code, name).await?;
        phone.save(&path)?;
        println!("Paired.");
        client.request(json!({"cmd": "GetStatus"})).await?;
        show_status(&client.status);
        client.close().await;
        return Ok(true);
    }

    let phone = saved
        .filter(|phone| phone.paired.is_some())
        .with_context(|| format!("\"{}\" isn't paired yet. Try: help", options.phone))?;
    let air = Way::find(&options).await?;
    match words[..] {
        ["time"] => measure(&air, &phone).await?,
        ["attack"] => {
            let report = attacks::run(&air, &phone).await?;
            println!(
                "\n{} refused, {} failed.",
                report.refused,
                report.failed.len()
            );
            return Ok(report.failed.is_empty());
        }
        _ => {
            let mut client = phone.connect(&air).await?;
            let result = run_client(&mut client, &words).await;
            client.close().await;
            result?;
        }
    }
    Ok(true)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    match run().await {
        Ok(true) => std::process::ExitCode::SUCCESS,
        Ok(false) => std::process::ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
