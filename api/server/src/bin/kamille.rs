//! Local account management. Run in a short-lived process with the migration login.
use kamille_api::{
    demo::{self, Outcome},
    identity::{
        CookieName, Identity,
        operator::{self, Change},
    },
};
use sqlx::{
    ConnectOptions, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{
    env,
    io::{self, IsTerminal, Read},
    process::ExitCode,
    time::Duration,
};

const HELP: &str = "Usage
  kamille users list
  kamille users create EMAIL USERNAME FIRST_NAME LAST_NAME
  kamille users disable EMAIL
  kamille users enable EMAIL
  kamille users reset-password EMAIL
  kamille registrations open|close|status
  kamille demo-seed EMAIL [--seed NUMBER] [--time-zone ZONE] [--force]
  kamille demo-seed EMAIL --refresh [--seed NUMBER]
  kamille demo-seed EMAIL --remove

For create and reset-password, pipe one password line to stdin.
Use a non-interactive pipe or file. Never pass a password as an argument.";
const DATABASE_ERROR: &str = "Database operation failed. Check the migration login and schema.";
type Result<T> = std::result::Result<T, &'static str>;

enum Command<'a> {
    List,
    Create(&'a str, &'a str, &'a str, &'a str),
    Disable(&'a str),
    Enable(&'a str),
    Reset(&'a str),
    Registration(Option<bool>),
    Demo(&'a str, DemoAction<'a>),
}

#[derive(Debug, PartialEq)]
enum DemoAction<'a> {
    Seed {
        seed: u64,
        force: bool,
        zone: Option<&'a str>,
    },
    Refresh {
        seed: u64,
    },
    Remove,
}

fn demo_action<'a>(options: &[&'a str]) -> Option<DemoAction<'a>> {
    let (mut seed, mut zone) = (None, None);
    let (mut force, mut refresh, mut remove) = (false, false, false);
    let mut options = options.iter();
    while let Some(option) = options.next() {
        let switch = match *option {
            "--seed" if seed.is_none() => {
                seed = Some(options.next()?.parse().ok()?);
                continue;
            }
            "--time-zone" if zone.is_none() => {
                zone = Some(*options.next()?);
                continue;
            }
            "--force" => &mut force,
            "--refresh" => &mut refresh,
            "--remove" => &mut remove,
            _ => return None,
        };
        if std::mem::replace(switch, true) {
            return None;
        }
    }
    match (force, refresh, remove, seed, zone) {
        (false, false, true, None, None) => Some(DemoAction::Remove),
        (false, true, false, seed, None) => Some(DemoAction::Refresh {
            seed: seed.unwrap_or(1),
        }),
        (force, false, false, seed, zone) => Some(DemoAction::Seed {
            seed: seed.unwrap_or(1),
            force,
            zone,
        }),
        _ => None,
    }
}

fn parse<'a>(args: &[&'a str]) -> Result<Command<'a>> {
    match args {
        ["users", "list"] => Ok(Command::List),
        ["users", "create", email, username, first, last] => {
            Ok(Command::Create(email, username, first, last))
        }
        ["users", "disable", email] => Ok(Command::Disable(email)),
        ["users", "enable", email] => Ok(Command::Enable(email)),
        ["users", "reset-password", email] => Ok(Command::Reset(email)),
        ["registrations", "open"] => Ok(Command::Registration(Some(true))),
        ["registrations", "close"] => Ok(Command::Registration(Some(false))),
        ["registrations", "status"] => Ok(Command::Registration(None)),
        ["demo-seed", email, options @ ..] if !email.starts_with("--") => {
            Ok(Command::Demo(email, demo_action(options).ok_or(HELP)?))
        }
        _ => Err(HELP),
    }
}

async fn demo(pool: &PgPool, email: &str, action: DemoAction<'_>) -> Result<()> {
    let options = |seed, force, time_zone| demo::Options {
        email,
        seed,
        force,
        time_zone,
    };
    let outcome = match action {
        DemoAction::Seed { seed, force, zone } => {
            demo::seed(pool, options(seed, force, zone)).await
        }
        DemoAction::Refresh { seed } => demo::refresh(pool, options(seed, false, None)).await,
        DemoAction::Remove => demo::remove(pool, email).await,
    };
    match outcome {
        Ok(Outcome::Added(counts)) => {
            println!("Demo data added.");
            for (label, n) in &counts {
                println!("  {n:>5} {label}");
            }
            if counts.contains(&("plays", 0)) {
                println!("Without INTEGRATIONS_KMS_KEY there is no listening history.");
            }
        }
        Ok(Outcome::Unchanged) => {
            println!("This account already has demo data. Nothing was changed.");
        }
        Ok(Outcome::Removed) => println!("Demo data removed."),
        Ok(Outcome::NothingToRemove) => {
            println!("This account has no demo data. Nothing was changed.");
        }
        Err(message) => {
            eprintln!("{message}");
            return Err("Nothing was changed.");
        }
    }
    Ok(())
}

fn password_line(input: impl Read) -> Result<String> {
    let mut password = String::new();
    input
        .take(515)
        .read_to_string(&mut password)
        .map_err(|_| "Cannot read password as UTF-8.")?;
    if password.ends_with('\n') {
        password.pop();
        if password.ends_with('\r') {
            password.pop();
        }
    }
    if password.contains(['\r', '\n', '\0'])
        || !(8..=128).contains(&password.encode_utf16().count())
    {
        return Err("Provide one password line of 8 to 128 characters.");
    }
    Ok(password)
}

fn password() -> Result<String> {
    if io::stdin().is_terminal() {
        return Err("Refusing to echo a password. Pipe it to stdin or use a protected input file.");
    }
    password_line(io::stdin().lock())
}

async fn connect() -> Result<PgPool> {
    let url = env::var("KAMILLE_MIGRATION_DATABASE_URL")
        .map_err(|_| "Missing KAMILLE_MIGRATION_DATABASE_URL.")?;
    if !url.starts_with("postgres://") && !url.starts_with("postgresql://") {
        return Err("Invalid KAMILLE_MIGRATION_DATABASE_URL.");
    }
    let options = url
        .parse::<PgConnectOptions>()
        .map_err(|_| "Invalid migration database URL.")?
        .application_name("kamille-cli")
        .options([
            ("timezone", "UTC"),
            ("lock_timeout", "5s"),
            ("statement_timeout", "15s"),
        ])
        .disable_statement_logging();
    PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(10))
        .connect_with(options)
        .await
        .map_err(|_| DATABASE_ERROR)
}

async fn registrations(pool: &PgPool, change: Option<bool>) -> Result<()> {
    let allowed = operator::registration_from_env()?;
    if !allowed && change == Some(true) {
        return Err("Registration is locked closed by KAMILLE_REGISTRATION. Database unchanged.");
    }
    let stored = if let Some(open) = change {
        sqlx::query_scalar::<_, bool>(
            "UPDATE kamille_auth.registration SET is_open=$1 WHERE singleton RETURNING is_open",
        )
        .bind(open)
        .fetch_one(pool)
        .await
    } else {
        sqlx::query_scalar("SELECT is_open FROM kamille_auth.registration WHERE singleton")
            .fetch_one(pool)
            .await
    }
    .map_err(|_| DATABASE_ERROR)?;
    let state = |open| if open { "open" } else { "closed" };
    println!(
        "{} (database {}, environment {})",
        state(allowed && stored),
        state(stored),
        state(allowed)
    );
    Ok(())
}

async fn run() -> Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    let args = args
        .iter()
        .map(|arg| arg.to_str().ok_or(HELP))
        .collect::<Result<Vec<_>>>()?;
    if matches!(args.as_slice(), ["help" | "-h" | "--help"]) {
        println!("{HELP}");
        return Ok(());
    }
    let command = parse(&args)?;
    let pool = connect().await?;
    if let Command::Demo(email, action) = command {
        return demo(&pool, email, action).await;
    }
    let secret = env::var("BETTER_AUTH_SECRET").map_err(|_| "Missing BETTER_AUTH_SECRET.")?;
    let auth = Identity::new(pool.clone(), secret.as_bytes(), CookieName::Secure)?;
    match command {
        Command::Registration(change) => registrations(&pool, change).await?,
        Command::Demo(..) => unreachable!("handled before the signing secret is read"),
        Command::List => {
            let rows = sqlx::query_as::<_, (String, Option<String>, bool)>(
                r#"SELECT email,username,disabled_at IS NULL FROM public."user" ORDER BY email"#,
            )
            .fetch_all(&pool)
            .await
            .map_err(|_| DATABASE_ERROR)?;
            println!("EMAIL\tUSERNAME\tSTATUS");
            for (email, username, enabled) in rows {
                println!(
                    "{}\t{}\t{}",
                    email.escape_debug(),
                    username.unwrap_or_default().escape_debug(),
                    if enabled { "enabled" } else { "disabled" }
                );
            }
        }
        Command::Create(email, username, first, last) => {
            operator::create(&auth, email, username, first, last, &password()?).await?;
            println!("Account created.");
        }
        Command::Disable(email) => {
            operator::change(&auth, email, Change::Disable).await?;
            println!("Account disabled and access revoked.");
        }
        Command::Enable(email) => {
            operator::change(&auth, email, Change::Enable).await?;
            println!("Account enabled.");
        }
        Command::Reset(email) => {
            operator::change(&auth, email, Change::ResetPassword(&password()?)).await?;
            println!("Password reset and access revoked.");
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_extra_arguments_without_echoing_them() {
        for args in [
            &[
                "users",
                "reset-password",
                "test@example.test",
                "secret-value",
            ][..],
            &[
                "users",
                "create",
                "test@example.test",
                "test",
                "First",
                "Last",
                "secret-value",
            ],
            &["registrations", "open", "secret-value"],
        ] {
            assert_eq!(parse(args).err(), Some(HELP));
            assert!(!HELP.contains("secret-value"));
        }
    }

    #[test]
    fn password_is_one_bounded_line_with_whitespace_preserved() {
        assert_eq!(
            password_line(" test 123 \r\n".as_bytes()).unwrap(),
            " test 123 "
        );
        for bad in [
            "",
            "short",
            "password\nsecond",
            "password\0",
            &"a".repeat(129),
            &"😀".repeat(65),
        ] {
            assert!(password_line(bad.as_bytes()).is_err());
        }
    }
}
