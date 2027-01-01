//! Local account management. Run in a short-lived process with the migration login.
use kamille_api::identity::{
    CookieName, Identity,
    operator::{self, Change, FEATURES},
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
  kamille admins list
  kamille admins add EMAIL
  kamille admins remove EMAIL [--last]
  kamille features list [EMAIL]
  kamille features enable EMAIL FEATURE
  kamille features disable EMAIL FEATURE [--connected]
  kamille registrations open|close|status
  kamille demo-seed EMAIL [OPTIONS]

For create and reset-password, pipe one password line to stdin.
Use a non-interactive pipe or file. Never pass a password as an argument.
Add --last to remove the only administrator whose account is enabled.
Add --connected to switch google_calendar off while a calendar is connected.";
const DATABASE_ERROR: &str = "Database operation failed. Check the migration login and schema.";
type Result<T> = std::result::Result<T, &'static str>;

enum Command<'a> {
    List,
    Create(&'a str, &'a str, &'a str, &'a str),
    Disable(&'a str),
    Enable(&'a str),
    Reset(&'a str),
    Admins,
    AddAdmin(&'a str),
    RemoveAdmin(&'a str, bool),
    Features(Option<&'a str>),
    Enabled(&'a str, &'a str),
    Disabled(&'a str, &'a str, bool),
    Registration(Option<bool>),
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
        ["admins", "list"] => Ok(Command::Admins),
        ["admins", "add", email] => Ok(Command::AddAdmin(email)),
        ["admins", "remove", email] => Ok(Command::RemoveAdmin(email, false)),
        ["admins", "remove", email, "--last"] => Ok(Command::RemoveAdmin(email, true)),
        ["features", "list"] => Ok(Command::Features(None)),
        ["features", "list", email] => Ok(Command::Features(Some(email))),
        ["features", "enable", email, name] => Ok(Command::Enabled(email, name)),
        ["features", "disable", email, name] => Ok(Command::Disabled(email, name, false)),
        [
            "features",
            "disable",
            email,
            name @ "google_calendar",
            "--connected",
        ] => Ok(Command::Disabled(email, name, true)),
        ["registrations", "open"] => Ok(Command::Registration(Some(true))),
        ["registrations", "close"] => Ok(Command::Registration(Some(false))),
        ["registrations", "status"] => Ok(Command::Registration(None)),
        _ => Err(HELP),
    }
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

async fn users(pool: &PgPool, admins: bool) -> Result<()> {
    let rows = sqlx::query_as::<_, (String, Option<String>, bool)>(
        r#"SELECT email,username,disabled_at IS NULL FROM public."user"
           WHERE NOT $1 OR account_type='admin' ORDER BY email"#,
    )
    .bind(admins)
    .fetch_all(pool)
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
    Ok(())
}

async fn features(auth: &Identity, email: Option<&str>) -> Result<()> {
    let Some(email) = email else {
        println!("FEATURE\tDESCRIPTION");
        for (name, about) in FEATURES {
            println!("{name}\t{about}");
        }
        return Ok(());
    };
    let on = operator::features(auth, email).await?;
    println!("FEATURE\tSTATUS\tDESCRIPTION");
    for (name, about) in FEATURES {
        let status = if on.iter().any(|flag| flag == name) {
            "on"
        } else {
            "off"
        };
        println!("{name}\t{status}\t{about}");
    }
    for name in &on {
        if !FEATURES.iter().any(|(known, _)| known == name) {
            println!("{}\ton\tNot used by this version", name.escape_debug());
        }
    }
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
    // It needs no signing secret and prints its own messages.
    if let ["demo-seed", rest @ ..] = args.as_slice() {
        let command = kamille_api::demo::Command::parse(rest)?;
        return command.run(&connect().await?).await;
    }
    let command = parse(&args)?;
    let pool = connect().await?;
    let secret = env::var("BETTER_AUTH_SECRET").map_err(|_| "Missing BETTER_AUTH_SECRET.")?;
    let auth = Identity::new(pool.clone(), secret.as_bytes(), CookieName::Secure)?;
    match command {
        Command::Registration(change) => registrations(&pool, change).await?,
        Command::List => users(&pool, false).await?,
        Command::Admins => users(&pool, true).await?,
        Command::AddAdmin(email) => {
            let (changed, name, email) = operator::add_admin(&auth, email).await?;
            println!(
                "{} <{}> {}",
                name.escape_debug(),
                email.escape_debug(),
                if changed {
                    "is now an administrator."
                } else {
                    "was already an administrator. Nothing changed."
                }
            );
        }
        Command::RemoveAdmin(email, last) => {
            let changed = operator::remove_admin(&auth, email, last).await?;
            println!(
                "{}",
                if changed {
                    "Account is no longer an administrator."
                } else {
                    "Account was not an administrator. Nothing changed."
                }
            );
        }
        Command::Features(email) => features(&auth, email).await?,
        Command::Enabled(email, name) | Command::Disabled(email, name, _) => {
            let on = matches!(command, Command::Enabled(..));
            let connected = matches!(command, Command::Disabled(.., true));
            let changed = operator::set_feature(&auth, email, name, on, connected).await?;
            let state = if on { "on" } else { "off" };
            if changed {
                println!("Feature {name} is now {state} for this account.");
            } else {
                println!("Feature {name} was already {state} for this account. Nothing changed.");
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
            &["admins", "remove", "test@example.test", "secret-value"],
            &["features", "enable", "test@example.test"],
            &[
                "features",
                "disable",
                "test@example.test",
                "another_feature",
                "--connected",
            ],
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
