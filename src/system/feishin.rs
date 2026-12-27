//! Users saved by Feishin on this computer, to sign in without writing anything.
//!
//! They are in the local storage of its window: a LevelDB database, which is copied to memory
//! before opening it. The files of Feishin are only read, and it may be running.

use crate::api::Session;
use crate::api::client::normalize_url;
use crate::api::parse::text;
use rusty_leveldb::{DB, LdbIterator, Options, in_memory};
use serde_json::Value;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{env, fs};

/// End of the key where Feishin keeps its servers; before it goes the address of its page.
const KEY: &[u8] = b"\0\x01store_authentication";

/// A Navidrome server saved in Feishin, with its user.
pub struct Profile {
    /// Name that the user gave to the server.
    pub name: String,
    /// Without token or hash, the password is needed.
    pub session: Session,
}

/// Databases of the copies of Feishin installed, the last used first.
fn databases() -> Vec<PathBuf> {
    let homes = match env::var_os("FLMUSIC_HOME") {
        Some(home) => vec![PathBuf::from(home).join("feishin")],
        None => {
            let flatpak = ".var/app/org.jeffvli.feishin/config/feishin";
            let usual = dirs::config_dir().map(|folder| folder.join("feishin"));
            usual.into_iter().chain(dirs::home_dir().map(|home| home.join(flatpak))).collect()
        }
    };
    let folders = homes.into_iter().map(|home| home.join("Local Storage").join("leveldb"));
    let mut found: Vec<PathBuf> = folders.filter(|folder| folder.is_dir()).collect();
    found.sort_by_cached_key(|folder| std::cmp::Reverse(last_change(folder)));
    found
}

/// Moment of the last change in the files of a folder.
fn last_change(folder: &Path) -> Option<SystemTime> {
    let files = fs::read_dir(folder).ok()?.flatten();
    files.filter_map(|file| file.metadata().ok()?.modified().ok()).max()
}

/// Whether Feishin has been used on this computer.
pub fn is_installed() -> bool {
    !databases().is_empty()
}

/// Reads the Navidrome servers saved in Feishin. The one in use goes first.
pub fn profiles() -> Vec<Profile> {
    let mut all: Vec<Profile> = Vec::new();
    for folder in databases() {
        let contents = read_store(&folder).unwrap_or_else(|error| {
            eprintln!("Can't read the servers of Feishin: {error}");
            Vec::new()
        });
        for profile in contents.iter().flat_map(|content| parse(content)) {
            let is_known = all.iter().any(|known| {
                (&known.session.url, &known.session.username)
                    == (&profile.session.url, &profile.session.username)
            });
            if !is_known {
                all.push(profile);
            }
        }
    }
    all
}

/// Reads what a copy of Feishin saved about its servers.
///
/// * `folder` - Folder of the database.
fn read_store(folder: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let options = Options { create_if_missing: false, ..in_memory() };
    let place = Path::new("db");
    for file in fs::read_dir(folder)?.flatten() {
        let name = file.file_name();
        // The other files are the lock and the logs.
        let is_data = name == "CURRENT"
            || name.to_string_lossy().starts_with("MANIFEST-")
            || Path::new(&name).extension().is_some_and(|kind| kind == "ldb" || kind == "log");
        if is_data {
            let mut copy = options.env.open_writable_file(&place.join(&name))?;
            copy.write_all(&fs::read(file.path())?)?;
        }
    }
    let mut database = DB::open(place, options)?;
    let mut entries = database.new_iter()?;
    let mut contents = Vec::new();
    while let Some((key, value)) = entries.next() {
        if key.ends_with(KEY) {
            contents.push(decode(&value));
        }
    }
    Ok(contents)
}

/// Gives a text of the local storage; its first byte tells how it's written.
fn decode(value: &[u8]) -> String {
    match value.split_first() {
        Some((0, rest)) => {
            let units = rest.as_chunks().0.iter().map(|pair| u16::from_le_bytes(*pair));
            char::decode_utf16(units).map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
        }
        Some((_, rest)) => rest.iter().copied().map(char::from).collect(),
        None => String::new(),
    }
}

/// Finds the Navidrome servers in what Feishin saves.
fn parse(content: &str) -> Vec<Profile> {
    let data: Value = serde_json::from_str(content).unwrap_or_default();
    let state = &data["state"];
    let current = text(&state["currentServer"], "id");
    let servers = state["serverList"].as_object().into_iter().flat_map(|list| list.values());
    let mut servers: Vec<&Value> =
        servers.filter(|server| server["type"] == "navidrome").collect();
    servers.sort_by_key(|server| text(server, "id") != current);
    servers.into_iter().map(profile).collect()
}

/// Converts a server of Feishin.
fn profile(server: &Value) -> Profile {
    let remote = text(server, "remoteUrl");
    let is_remote = server["preferRemoteUrl"] == true && !remote.is_empty();
    let url = if is_remote { remote } else { text(server, "url") };
    // It's "u=user&s=salt&t=hash", with nothing escaped, so the user could have any sign.
    let credential = text(server, "credential");
    let mut parts = credential.rsplitn(3, '&');
    let mut part = |name: &str| {
        parts.next().and_then(|part| part.strip_prefix(name)).unwrap_or_default().to_owned()
    };
    let (hash, salt) = (part("t="), part("s="));
    Profile {
        name: text(server, "name"),
        session: Session {
            url: normalize_url(&url),
            username: text(server, "username"),
            user_id: text(server, "userId"),
            is_admin: server["isAdmin"] == true,
            token: text(server, "ndCredential"),
            salt,
            hash,
            server_name: String::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAVED: &str = r#"{"state":{"currentServer":{"id":"b"},"deviceId":"x","serverList":{
        "a":{"id":"a","type":"navidrome","name":"Casa","url":"http://a:4533/","username":"ana",
            "userId":"1","isAdmin":true,"credential":"","savePassword":false},
        "b":{"id":"b","type":"navidrome","name":"Música","url":"http://b","username":"t=&s",
            "remoteUrl":"https://b.org","preferRemoteUrl":true,"userId":"2",
            "credential":"u=t=&s&s=salt&t=hash","ndCredential":"token"},
        "c":{"id":"c","type":"jellyfin","name":"Otro","url":"http://c","username":"ana"}
    }},"version":2}"#;

    #[test]
    fn finds_the_navidrome_servers() {
        let found = parse(SAVED);
        assert_eq!(found.len(), 2);
        let first = &found[0].session;
        assert_eq!((first.url.as_str(), first.username.as_str()), ("https://b.org", "t=&s"));
        assert_eq!((first.salt.as_str(), first.hash.as_str()), ("salt", "hash"));
        assert_eq!((first.token.as_str(), first.is_admin), ("token", false));
        // After signing out in Feishin only the server and the user are left.
        let second = &found[1].session;
        assert_eq!((second.url.as_str(), second.is_admin), ("http://a:4533", true));
        assert!(second.token.is_empty() && second.hash.is_empty());
        assert!(parse("").is_empty());
    }

    #[test]
    fn reads_the_database_of_feishin() {
        let options = in_memory();
        let disk = std::rc::Rc::clone(&options.env);
        let mut database = DB::open("db", options).unwrap();
        let value: Vec<u8> = std::iter::once(1).chain(SAVED.chars().map(|c| c as u8)).collect();
        database.put(b"_file://\0\x01store_authentication", &value).unwrap();
        database.put(b"_file://\0\x01other", b"\x01{}").unwrap();
        database.close().unwrap();
        let folder = env::temp_dir().join(format!("flmusic-feishin-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for name in disk.children(Path::new("db")).unwrap() {
            let mut content = Vec::new();
            let mut file = disk.open_sequential_file(&Path::new("db").join(&name)).unwrap();
            file.read_to_end(&mut content).unwrap();
            fs::write(folder.join(&name), content).unwrap();
        }
        let contents = read_store(&folder).unwrap();
        assert_eq!(contents, [SAVED]);
        fs::remove_dir_all(&folder).unwrap();
        assert!(read_store(&folder).is_err());
    }

    #[test]
    fn reads_both_ways_of_writing_a_text() {
        let wide: Vec<u8> = "añ€".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode(&[&[0], wide.as_slice()].concat()), "añ€");
        assert_eq!(decode(b"\x01a\xf1"), "añ");
        assert_eq!(decode(b""), "");
    }
}
