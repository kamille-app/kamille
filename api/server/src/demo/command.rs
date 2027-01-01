//! The command line of `kamille demo-seed`. It says what it is about to do,
//! does all of it in one transaction, and otherwise changes nothing.
use super::*;
use sqlx::PgPool;
use std::env;

pub const HELP: &str = "Usage
  kamille demo-seed EMAIL [--seed NUMBER] [--time-zone ZONE] [--force]
  kamille demo-seed EMAIL --refresh
  kamille demo-seed EMAIL --remove

Fills one account with four months of invented data. Set EMAIL_DELIVERY to the
value that the API uses. Unless it is off or allowlist, add --mail-is-live to
confirm that you mean an installation that sends mail to real people.";

const STAYS: &str = "What the account added itself stays, except\n\
    - its changes to demo rows, its subtasks under demo tasks, and its diary entries on demo titles.\n\
    - the nutrition plan, if it came from the demo: every goal, daily target, weekly check-in and the\n\
    \u{20} body data in it, also those that the account set itself.\n\
    Likes and comments by other people on the demo workouts are deleted, too.";
const DEMO_PLAN: &str = "The weekly check-in of the invented nutrition plan sends nothing: its mail, push \
     message and notice are switched off in the notification settings of the account.";
const OWN_PLAN: &str = "The account has a nutrition plan of its own. The invented food can make its weekly \
     check-in due, and the check-in calculates from it. The app then sends mail about it, unless \
     the account switched that off.";
/// What a job or a person can still cause later. The list is in docs/cli.md, too.
const MAIL: &str = "Where the server sends mail, this account can still get\n\
    - the daily, weekly or monthly summary, if the account switches it on. It contains the invented data.\n\
    - mail about a friend request, like or comment from a real person, not from the invented friends.\n\
    - mail about its own sign-ins, password and connected services, as any account.";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Seed { force: bool },
    Refresh,
    Remove,
}

#[derive(PartialEq, Debug)]
pub struct Command<'a> {
    email: &'a str,
    action: Action,
    seed: Option<u64>,
    /// The account's time zone, if it has none yet. The website sets it when
    /// somebody first signs in.
    time_zone: Option<&'a str>,
    mail_is_live: bool,
}

impl<'a> Command<'a> {
    pub fn parse(args: &[&'a str]) -> std::result::Result<Self, &'static str> {
        let [email, options @ ..] = args else {
            return Err(HELP);
        };
        let (mut seed, mut time_zone) = (None, None);
        let (mut force, mut refresh, mut remove, mut mail_is_live) = (false, false, false, false);
        let mut options = options.iter();
        while let Some(option) = options.next() {
            let flag = match *option {
                "--seed" if seed.is_none() => {
                    let number = options.next().and_then(|n| n.parse::<u64>().ok());
                    seed = Some(number.ok_or(HELP)?);
                    continue;
                }
                "--time-zone" if time_zone.is_none() => {
                    time_zone = Some(*options.next().ok_or(HELP)?);
                    continue;
                }
                "--force" => &mut force,
                "--refresh" => &mut refresh,
                "--remove" => &mut remove,
                "--mail-is-live" => &mut mail_is_live,
                _ => return Err(HELP),
            };
            if std::mem::replace(flag, true) {
                return Err(HELP);
            }
        }
        let action = match (refresh, remove) {
            (false, false) => Action::Seed { force },
            (true, false) if !force && time_zone.is_none() => Action::Refresh,
            (false, true) if !force && time_zone.is_none() && seed.is_none() => Action::Remove,
            _ => return Err(HELP),
        };
        if email.starts_with('-') {
            return Err(HELP);
        }
        Ok(Self {
            email,
            action,
            seed,
            time_zone,
            mail_is_live,
        })
    }

    pub async fn run(&self, pool: &PgPool) -> std::result::Result<(), &'static str> {
        let mode = env::var("EMAIL_DELIVERY").ok();
        let done = match mail_allows(mode.as_deref(), self.mail_is_live) {
            Ok(()) => self.apply(pool).await,
            Err(message) => Err(message.into()),
        };
        done.map_err(|message| {
            eprintln!("{message}");
            "Nothing was changed."
        })
    }

    async fn apply(&self, pool: &PgPool) -> Result<()> {
        let mut tx = pool.begin().await.map_err(database)?;
        // The lock also makes a second run wait for the first.
        let Some(user) = demo_people::find(&mut tx, self.email).await? else {
            if self.action != Action::Remove {
                return Err("No account has this email address.".into());
            }
            println!(
                "No account has this email address. Removing invented friends, books and films \
                 that belong to no account any more."
            );
            let gone = remove_orphans(&mut tx).await?;
            tx.commit().await.map_err(database)?;
            println!("Removed {gone} invented friends.");
            return Ok(());
        };
        let mut s = Seeder::new(tx, user, self.seed.unwrap_or(1), self.time_zone).await?;
        let has_demo = s.has_demo().await?;
        let friends = s.friend_emails().join(" and ");
        let who = s.describe().await?;
        // IDs come from the seed. With another one, a project that `remove` keeps
        // would not be found again and appear twice.
        if self.action == Action::Refresh
            && let Some(noted) = s.noted_seed().await?
        {
            if self.seed.is_some_and(|seed| seed != noted) {
                return Err(format!(
                    "The demo data of {who} was made with --seed {noted}, and --refresh keeps that. \
                     Leave --seed out. For other data, use --remove and then add it again."
                ));
            }
            s.seed = noted;
        }
        // A real connection to Whoop has the row of the demo one, so it would go
        // with it. A refresh also adds workouts, which Hevy would receive.
        let connected = match self.action {
            Action::Remove => s.has_credentials().await?,
            _ => s.is_connected().await?,
        };
        if connected && has_demo && !matches!(self.action, Action::Seed { .. }) {
            return Err(format!(
                "{who} has a connected service. Disconnect every service on its Integrations page, \
                 wait a minute and try again."
            ));
        }
        match self.action {
            Action::Remove if !has_demo => {
                println!("{who} has no demo data. Nothing was changed.");
                return Ok(());
            }
            Action::Remove => {
                println!(
                    "Removing the demo data of {who}, and the invented friends {friends}.\n\
                     {STAYS}"
                );
                s.remove().await?;
                s.tx.commit().await.map_err(database)?;
                println!("Demo data removed.");
                return Ok(());
            }
            Action::Refresh if !has_demo => {
                return Err(format!("{who} has no demo data to refresh."));
            }
            Action::Refresh => {
                println!(
                    "Replacing the demo data of {who}, and the invented friends {friends}.\n\
                     {STAYS}"
                );
                s.remove().await?;
            }
            Action::Seed { .. } if has_demo => {
                println!("{who} already has demo data. Nothing was changed.");
                return Ok(());
            }
            Action::Seed { force } => {
                // A change here would be sent to Todoist or Hevy, and an import
                // would mix with the demo days. There is no safe way to force it.
                if connected {
                    return Err(format!(
                        "{who} has a connected service, or had Whoop or Spotify connected. Use another account."
                    ));
                }
                let own = s.has_data().await?;
                if own && !force {
                    return Err(format!(
                        "{who} already has data. Use another account, or add --force to put the demo data next to it."
                    ));
                }
                println!(
                    "Adding {DAYS} days of invented data to {who}{}.\n\
                     Creating two invented friends for it, {friends}.\n\
                     No other account is changed. This command itself contacts no service and sends no mail.",
                    if own {
                        ", next to the data it already has.\nIts real friends see the invented posts in their feed"
                    } else {
                        ""
                    }
                );
            }
        }
        let own_plan = s.has_plan().await?;
        s.fill().await?;
        s.forget_receipts().await?;
        let counts = s.counts().await?;
        s.tx.commit().await.map_err(database)?;
        println!("Demo data added.");
        for (label, n) in &counts {
            println!("{n:>7} {label}");
        }
        if counts.contains(&("plays", 0)) {
            println!("Without INTEGRATIONS_KMS_KEY there is no listening history.");
        }
        println!(
            "Whoop and Spotify look connected, so that the app shows this data. They are not.\n\
             Remove everything with --remove, also after the account was deleted.\n"
        );
        println!("{}\n{MAIL}", if own_plan { OWN_PLAN } else { DEMO_PLAN });
        Ok(())
    }
}

/// An installation with real people sends mail. This command cannot see how the
/// API was started, so it asks for the same setting and does not guess.
fn mail_allows(mode: Option<&str>, confirmed: bool) -> std::result::Result<(), &'static str> {
    if confirmed {
        return Ok(());
    }
    match mode.map(str::to_ascii_lowercase).as_deref() {
        Some("off" | "allowlist") => Ok(()),
        Some("live") => Err(
            "EMAIL_DELIVERY is live, so this looks like an installation with real people. \
             Add --mail-is-live if you mean this one.",
        ),
        _ => Err(
            "Set EMAIL_DELIVERY to off, allowlist or live, as for the API. \
             This command then refuses an installation that sends mail to real people.",
        ),
    }
}

impl Seeder {
    /// Enough to recognize the account, before anything is changed.
    async fn describe(&mut self) -> Result<String> {
        let (email, username, created) = sqlx::query_as::<_, (String, Option<String>, NaiveDate)>(
            "SELECT email,username,created_at::date FROM public.\"user\" WHERE id=$1",
        )
        .bind(&self.user)
        .fetch_one(&mut *self.tx)
        .await
        .map_err(database)?;
        Ok(format!(
            "{} ({}, created {created})",
            email.escape_debug(),
            username
                .unwrap_or_else(|| "no username".into())
                .escape_debug()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_that_do_not_fit_together_are_refused() {
        let email = "demo@demo.invalid";
        let seed = |force, seed, time_zone, mail_is_live| {
            Ok(Command {
                email,
                action: Action::Seed { force },
                seed,
                time_zone,
                mail_is_live,
            })
        };
        assert_eq!(Command::parse(&[email]), seed(false, None, None, false));
        assert_eq!(
            Command::parse(&[
                email,
                "--time-zone",
                "Europe/Berlin",
                "--force",
                "--seed",
                "7",
                "--mail-is-live"
            ]),
            seed(true, Some(7), Some("Europe/Berlin"), true)
        );
        for (flag, action) in [("--refresh", Action::Refresh), ("--remove", Action::Remove)] {
            assert_eq!(Command::parse(&[email, flag]).unwrap().action, action);
        }
        for args in [
            &[][..],
            &["--remove"],
            &["--remove", email],
            &[email, "extra"],
            &[email, "--force", "--force"],
            &[email, "--seed"],
            &[email, "--seed", "-1"],
            &[email, "--time-zone"],
            &[email, "--remove", "--refresh"],
            &[email, "--remove", "--force"],
            &[email, "--remove", "--seed", "2"],
            &[email, "--refresh", "--force"],
        ] {
            assert_eq!(Command::parse(args), Err(HELP), "{args:?}");
        }
    }

    #[test]
    fn live_or_unknown_mail_needs_a_confirmation() {
        for mode in ["off", "OFF", "allowlist"] {
            assert!(mail_allows(Some(mode), false).is_ok(), "{mode}");
        }
        for mode in [Some("live"), Some("Live"), Some(""), Some("typo"), None] {
            assert!(mail_allows(mode, false).is_err(), "{mode:?}");
            assert!(mail_allows(mode, true).is_ok(), "{mode:?}");
        }
    }
}
