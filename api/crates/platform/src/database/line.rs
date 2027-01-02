//! A line to the test database that gets cut at a chosen moment, as when the database
//! restarts while a job saves something. Any crate can use it in its tests. It leads only to
//! a database on this machine.
use crate::outside::loopback;
use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
};

/// Which side of the last word gets lost.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cut {
    /// The database never gets it.
    Before,
    /// The database has done it, and only its answer does not come back.
    After,
}
struct Plan {
    cut: Cut,
    words: &'static [&'static str],
    done: oneshot::Sender<Held>,
}
/// A connection that the database has lost. Its client notices that when this is dropped. So
/// what a test does before comes first, however slow the machine is.
pub struct Held {
    _client: oneshot::Sender<()>,
}
impl Plan {
    /// The side of the database is closed by now.
    async fn tell(self) {
        let (held, free) = oneshot::channel::<()>();
        // Nobody may wait for it any more, which drops it at once.
        let _ = self.done.send(Held { _client: held });
        let _ = free.await;
    }
}
pub struct Line {
    url: String,
    plan: Arc<Mutex<Option<Plan>>>,
}
impl Line {
    /// A line to the database with this address. It stays for as long as the test runs.
    pub async fn to(database: &str) -> Self {
        let mut url = url::Url::parse(database).unwrap();
        let address = format!("{}:{}", url.host_str().unwrap(), url.port().unwrap());
        let database = loopback(&address).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        url.set_host(Some("127.0.0.1")).unwrap();
        url.set_port(Some(port)).unwrap();
        let plan = Arc::<Mutex<Option<Plan>>>::default();
        let plans = plan.clone();
        tokio::spawn(async move {
            loop {
                let (client, _) = listener.accept().await.unwrap();
                tokio::spawn(carry(client, database, plans.clone()));
            }
        });
        Self {
            url: url.into(),
            plan,
        }
    }
    /// The address of the database by way of this line.
    pub fn url(&self) -> &str {
        &self.url
    }
    /// Cuts the next connection that sends these words in this order, at the last one. The
    /// receiver hears when that has happened, and decides when the client may notice it. Other
    /// connections stay.
    pub fn cut(&self, cut: Cut, words: &'static [&'static str]) -> oneshot::Receiver<Held> {
        let (done, cut_now) = oneshot::channel();
        let plan = Plan { cut, words, done };
        let before = self.plan.lock().unwrap().replace(plan);
        assert!(before.is_none(), "the line still waits for another cut");
        cut_now
    }
}

/// Where the next one of these words ends in what came so far.
fn heard(said: &[u8], word: &str) -> Option<usize> {
    let at = said.windows(word.len()).position(|w| w == word.as_bytes());
    at.map(|at| at + word.len())
}
/// The database says so when it is done with everything that it was asked.
fn ready(answer: &[u8]) -> bool {
    answer.len() >= 6 && answer[answer.len() - 6..].starts_with(b"Z\0\0\0\x05")
}

/// Carries one connection. Its end closes both sides.
async fn carry(mut client: TcpStream, database: SocketAddr, plans: Arc<Mutex<Option<Plan>>>) {
    let Ok(mut server) = TcpStream::connect(database).await else {
        return;
    };
    let (mut asked, mut answered) = (vec![0; 65536], vec![0; 65536]);
    // What the client said since the last word, and how many of them it has said.
    let (mut said, mut words) = (vec![], 0);
    // What came back of the answer that gets lost.
    let mut lost: Option<(Plan, Vec<u8>)> = None;
    loop {
        tokio::select! {
            read = client.read(&mut asked) => {
                let Ok(count @ 1..) = read else { return };
                let mut before = None;
                if lost.is_none() {
                    let mut plan = plans.lock().unwrap();
                    if plan.is_none() {
                        // What it says before somebody waits for it does not count.
                        (said, words) = (vec![], 0);
                    } else {
                        said.extend_from_slice(&asked[..count]);
                    }
                    while let Some(word) = plan.as_ref().and_then(|plan| plan.words.get(words))
                        && let Some(end) = heard(&said, word)
                    {
                        said.drain(..end);
                        words += 1;
                    }
                    if plan.as_ref().is_some_and(|plan| plan.words.len() == words) {
                        let plan = plan.take().unwrap();
                        match plan.cut {
                            Cut::Before => before = Some(plan),
                            Cut::After => lost = Some((plan, vec![])),
                        }
                    }
                }
                if let Some(plan) = before {
                    drop(server);
                    plan.tell().await;
                    return;
                }
                if server.write_all(&asked[..count]).await.is_err() { return }
            }
            read = server.read(&mut answered) => {
                let Ok(count @ 1..) = read else { return };
                let Some((_, answer)) = &mut lost else {
                    if client.write_all(&answered[..count]).await.is_err() { return }
                    continue;
                };
                answer.extend_from_slice(&answered[..count]);
                if ready(answer) {
                    drop(server);
                    lost.unwrap().0.tell().await;
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::{sync::mpsc, time::timeout};

    /// Stands for the database: tells what it hears, and says that it is ready.
    async fn database() -> (String, mpsc::UnboundedReceiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "postgres://me:secret@{}/some",
            listener.local_addr().unwrap()
        );
        let (tell, heard) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok((mut client, _)) = listener.accept().await {
                let tell = tell.clone();
                tokio::spawn(async move {
                    let mut said = [0; 99];
                    while let Ok(count @ 1..) = client.read(&mut said).await {
                        let said = String::from_utf8_lossy(&said[..count]).into_owned();
                        tell.send(said).unwrap();
                        client.write_all(b"Z\0\0\0\x05I").await.unwrap();
                    }
                });
            }
        });
        (url, heard)
    }
    /// Whether an answer comes back.
    async fn say(client: &mut TcpStream, text: &str) -> bool {
        client.write_all(text.as_bytes()).await.unwrap();
        matches!(client.read(&mut [0; 99]).await, Ok(1..))
    }

    #[tokio::test]
    async fn a_line_is_cut_once_on_the_side_that_was_asked_for() {
        let (url, mut heard) = database().await;
        let line = Line::to(&url).await;
        let address = url::Url::parse(line.url()).unwrap();
        assert_eq!((address.username(), address.path()), ("me", "/some"));
        let address = format!("127.0.0.1:{}", address.port().unwrap());
        for cut in [Cut::Before, Cut::After] {
            let mut client = TcpStream::connect(&address).await.unwrap();
            let mut other = TcpStream::connect(&address).await.unwrap();
            // Neither counts: nobody waited for it yet, or it is the wrong order.
            assert!(say(&mut client, "save end").await);
            let done = line.cut(cut, &["save", "end"]);
            assert!(say(&mut client, "end").await);
            // A word may come in two parts.
            assert!(say(&mut client, "sa").await);
            assert!(say(&mut client, "ve").await);
            assert!(say(&mut other, "end").await);
            client.write_all(b"the end").await.unwrap();
            let held = done.await.unwrap();
            // It does not know yet.
            let wait = Duration::from_millis(50);
            assert!(timeout(wait, client.read(&mut [0; 99])).await.is_err());
            drop(held);
            assert!(!matches!(client.read(&mut [0; 99]).await, Ok(1..)));
            assert!(say(&mut other, "save end").await);
            let mut all = vec![];
            while let Ok(text) = heard.try_recv() {
                all.push(text);
            }
            assert_eq!(all.iter().any(|text| text == "the end"), cut == Cut::After);
        }
    }

    #[tokio::test]
    #[should_panic(expected = "is not an address of this machine")]
    async fn a_line_leads_to_this_machine_only() {
        Line::to("postgres://me:secret@203.0.113.7:5432/some").await;
    }
}
