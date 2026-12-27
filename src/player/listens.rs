//! Finished listens that the server doesn't know yet.
//!
//! They are kept in a file until the server accepts them, so what is heard without a connection
//! counts too, at the moment in which it was heard.

use crate::api::{ApiError, Client, library};
use crate::config;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::{fs, thread};

/// A song that has been listened to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listen {
    /// User of the server that listened to it.
    pub user_id: String,
    pub song_id: String,
    /// Moment in which the song started, in Unix milliseconds.
    pub started: i64,
    /// Playlist it was played from, if any.
    #[serde(default)]
    pub playlist: Option<String>,
}

/// The listens that are waiting. Its copies share the same list.
#[derive(Clone)]
pub struct Listens {
    inner: Arc<Inner>,
}

/// What every copy shares.
struct Inner {
    file: PathBuf,
    waiting: Mutex<Vec<Listen>>,
    /// Held while they are being sent, so that none is sent twice.
    sending: Mutex<()>,
}

impl Listens {
    /// Reads the listens that were left in a file by the last session.
    pub fn open(file: PathBuf) -> Self {
        let saved = fs::read(&file).ok();
        let waiting = saved.and_then(|content| serde_json::from_slice(&content).ok());
        let waiting = Mutex::new(waiting.unwrap_or_default());
        Self { inner: Arc::new(Inner { file, waiting, sending: Mutex::new(()) }) }
    }

    /// Changes the list and saves it.
    fn change(&self, change: impl FnOnce(&mut Vec<Listen>)) {
        let mut waiting = self.inner.waiting.lock().unwrap();
        change(&mut waiting);
        let content = serde_json::to_vec(&*waiting).expect("plain data");
        if let Err(error) = config::write_private(&self.inner.file, &content) {
            eprintln!("Can't save the listens: {error}");
        }
    }

    /// Listens of a user, oldest first.
    fn of(&self, user_id: &str) -> Vec<Listen> {
        let waiting = self.inner.waiting.lock().unwrap();
        waiting.iter().filter(|listen| listen.user_id == user_id).cloned().collect()
    }

    /// Notes a listen and tries to send everything that is waiting.
    pub fn add(&self, listen: Listen, client: &Arc<Client>) {
        let (listens, client) = (self.clone(), Arc::clone(client));
        // The file may be on a slow disk, and the player can't wait for it.
        thread::spawn(move || {
            listens.change(|waiting| waiting.push(listen));
            listens.send(&client);
        });
    }

    /// Tries to send in the background what is waiting, if there is something.
    pub fn send_later(&self, client: &Arc<Client>) {
        if self.inner.waiting.lock().unwrap().is_empty() {
            return;
        }
        let (listens, client) = (self.clone(), Arc::clone(client));
        thread::spawn(move || listens.send(&client));
    }

    /// Sends the listens of the user of a client. The ones that fail wait for the next time.
    fn send(&self, client: &Client) {
        let _guard = self.inner.sending.lock().unwrap();
        for listen in self.of(&client.session().user_id) {
            match library::scrobble(client, &listen) {
                Ok(()) => self.change(|waiting| {
                    if let Some(place) = waiting.iter().position(|other| *other == listen) {
                        waiting.remove(place);
                    }
                }),
                Err(error) => {
                    eprintln!("Scrobble: {error}");
                    if !matches!(error, ApiError::Server(_)) {
                        // There's no connection: the others would fail too.
                        return;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Session;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Answer of a server that accepts the listen.
    const OK: &str = r#"{"subsonic-response":{"status":"ok"}}"#;

    /// Listen of a user to a song.
    fn listen(user: &str, song: &str) -> Listen {
        Listen {
            user_id: user.into(),
            song_id: song.into(),
            started: 1_700_000_000_123,
            playlist: (song == "b").then(|| "list 1".into()),
        }
    }

    /// Client of the user "me" in a server.
    fn client(url: String) -> Client {
        let session = Session { url, user_id: "me".into(), ..Session::default() };
        Client::new(session, String::new)
    }

    /// Server that gives these answers, one for each request. Returns its address, and a thread
    /// that ends with the requested paths.
    fn server(answers: Vec<&'static str>) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = thread::spawn(move || {
            let answer = |body: &str| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let size = stream.read(&mut request).unwrap();
                let head = "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length:";
                write!(stream, "{head} {}\r\n\r\n{body}", body.len()).unwrap();
                let request = String::from_utf8_lossy(&request[..size]).into_owned();
                request.split(' ').nth(1).unwrap().to_owned()
            };
            answers.into_iter().map(answer).collect()
        });
        (url, requests)
    }

    /// File that no other test uses.
    fn file(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("fl-music-listens-{}", std::process::id()));
        let file = folder.join(name);
        _ = fs::remove_file(&file);
        file
    }

    #[test]
    fn keeps_what_is_heard_without_a_connection_and_sends_it_later() {
        let file = file("offline.json");
        let listens = Listens::open(file.clone());
        listens.change(|waiting| waiting.extend(["a", "b"].map(|song| listen("me", song))));
        // Nobody listens on this port.
        listens.send(&client("http://127.0.0.1:1".into()));
        assert_eq!(listens.of("me").len(), 2);

        let listens = Listens::open(file.clone());
        let (url, requests) = server(vec![OK, OK]);
        listens.send(&client(url));
        let requests = requests.join().unwrap();
        assert!(requests[0].contains("id=a&submission=true&time=1700000000123"), "{requests:?}");
        assert!(!requests[0].contains("playlist"), "{requests:?}");
        assert!(requests[1].ends_with("playlistId=list%201"), "{requests:?}");
        assert!(Listens::open(file).of("me").is_empty());
    }

    #[test]
    fn a_rejected_listen_does_not_hold_the_others_nor_get_lost() {
        let listens = Listens::open(file("rejected.json"));
        listens.change(|waiting| waiting.extend(["a", "b"].map(|song| listen("me", song))));
        let (url, requests) = server(vec!["not json", OK]);
        listens.send(&client(url));
        requests.join().unwrap();
        assert_eq!(listens.of("me"), [listen("me", "a")]);
    }

    #[test]
    fn never_sends_the_listens_of_another_user() {
        let listens = Listens::open(file("users.json"));
        listens.change(|waiting| waiting.extend([listen("other", "a"), listen("me", "b")]));
        let (url, requests) = server(vec![OK]);
        listens.send(&client(url));
        assert!(requests.join().unwrap()[0].contains("id=b&"));
        assert_eq!(listens.of("other").len(), 1);
    }
}
