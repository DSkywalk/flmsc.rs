//! Password of the user, kept by the keyring of the system.
//!
//! It's only needed to renew the session when it expires. Without a keyring nothing is saved: the
//! session works until it expires, and then the user has to sign in again.

use crate::config;

/// Saves the password.
///
/// * `account` - User and server that it belongs to.
pub fn save(account: &str, password: &str) {
    report("save", platform::save(account, password));
}

/// Reads the password. Empty if it isn't there.
pub fn load(account: &str) -> String {
    report("read", platform::load(account)).flatten().unwrap_or_default()
}

/// Forgets the password.
pub fn delete(account: &str) {
    report("delete", platform::delete(account));
}

/// Writes in the log what went wrong and goes on without it.
fn report<T>(action: &str, result: Result<T, Box<dyn std::error::Error>>) -> Option<T> {
    result.map_err(|error| eprintln!("Couldn't {action} the password: {error}")).ok()
}

/// Whether the keyring can be used; the tests of the app must not touch the user's one.
fn is_allowed() -> bool {
    !config::is_test_home()
}

#[cfg(target_os = "linux")]
mod platform {
    use super::is_allowed;
    use std::collections::HashMap;
    use std::error::Error;
    use std::thread;
    use std::time::Duration;
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    /// A secret as the service sends it: session, parameters, content and type.
    type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

    const SERVICE: &str = "org.freedesktop.secrets";
    const LABEL: &str = "FL.music";

    /// Tries to unlock the keyring, once per second, while the user writes its password.
    const UNLOCK_SECONDS: u32 = 60;

    /// Connection with the keyring.
    struct Keyring {
        bus: Connection,
        session: OwnedObjectPath,
    }

    impl Keyring {
        /// Opens a session with the keyring of the user.
        fn open() -> Result<Self, Box<dyn Error>> {
            let bus = Connection::session()?;
            let service = proxy(&bus, "/org/freedesktop/secrets", "Service")?;
            let (_, session): (OwnedValue, OwnedObjectPath) =
                service.call("OpenSession", &("plain", Value::from("")))?;
            Ok(Self { bus, session })
        }

        /// The service itself.
        fn service(&self) -> Result<Proxy<'_>, Box<dyn Error>> {
            proxy(&self.bus, "/org/freedesktop/secrets", "Service")
        }

        /// Unlocks something, asking the user if it's needed.
        fn unlock(&self, path: &OwnedObjectPath) -> Result<(), Box<dyn Error>> {
            let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) =
                self.service()?.call("Unlock", &(vec![path]))?;
            if prompt.as_str() == "/" {
                return Ok(());
            }
            proxy(&self.bus, prompt.as_str(), "Prompt")?.call::<_, _, ()>("Prompt", &(""))?;
            let service = self.service()?;
            for _ in 0..UNLOCK_SECONDS {
                thread::sleep(Duration::from_secs(1));
                let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) =
                    service.call("Unlock", &(vec![path]))?;
                if prompt.as_str() == "/" {
                    return Ok(());
                }
            }
            Err("the keyring is still locked".into())
        }

        /// Finds the entry of an account.
        fn find(&self, account: &str) -> Result<Option<OwnedObjectPath>, Box<dyn Error>> {
            let (open, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) =
                self.service()?.call("SearchItems", &(attributes(account)))?;
            if let Some(path) = open.into_iter().next() {
                return Ok(Some(path));
            }
            let Some(path) = locked.into_iter().next() else {
                return Ok(None);
            };
            self.unlock(&path)?;
            Ok(Some(path))
        }
    }

    /// Prepares the calls to an object of the keyring.
    fn proxy<'a>(bus: &Connection, path: &str, name: &str) -> Result<Proxy<'a>, Box<dyn Error>> {
        let interface = format!("org.freedesktop.Secret.{name}");
        Ok(Proxy::new(bus, SERVICE, path.to_owned(), interface)?)
    }

    /// Data that identifies the entry of an account.
    fn attributes(account: &str) -> HashMap<&'static str, String> {
        HashMap::from([("application", "flmusic".to_owned()), ("account", account.to_owned())])
    }

    /// Saves the password of an account.
    pub fn save(account: &str, password: &str) -> Result<(), Box<dyn Error>> {
        if !is_allowed() {
            return Ok(());
        }
        let keyring = Keyring::open()?;
        let collection: OwnedObjectPath = keyring.service()?.call("ReadAlias", &("default"))?;
        if collection.as_str() == "/" {
            return Err("there is no default keyring".into());
        }
        keyring.unlock(&collection)?;
        let properties: HashMap<&str, Value> = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Value::from(LABEL)),
            ("org.freedesktop.Secret.Item.Attributes", Value::from(attributes(account))),
        ]);
        let content = password.as_bytes().to_vec();
        let secret: Secret = (keyring.session.clone(), Vec::new(), content, "text/plain".into());
        let _: (OwnedObjectPath, OwnedObjectPath) =
            proxy(&keyring.bus, collection.as_str(), "Collection")?
                .call("CreateItem", &(properties, secret, true))?;
        Ok(())
    }

    /// Reads the password of an account, if there is one.
    pub fn load(account: &str) -> Result<Option<String>, Box<dyn Error>> {
        if !is_allowed() {
            return Ok(None);
        }
        let keyring = Keyring::open()?;
        let Some(path) = keyring.find(account)? else {
            return Ok(None);
        };
        let secret: Secret =
            proxy(&keyring.bus, path.as_str(), "Item")?.call("GetSecret", &(&keyring.session))?;
        Ok(Some(String::from_utf8(secret.2)?))
    }

    /// Forgets the password of an account.
    pub fn delete(account: &str) -> Result<(), Box<dyn Error>> {
        if !is_allowed() {
            return Ok(());
        }
        let keyring = Keyring::open()?;
        if let Some(path) = keyring.find(account)? {
            let _: OwnedObjectPath =
                proxy(&keyring.bus, path.as_str(), "Item")?.call("Delete", &())?;
        }
        Ok(())
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use super::is_allowed;
    use std::error::Error;

    /// Entry of an account in the keyring.
    fn entry(account: &str) -> Result<keyring::Entry, Box<dyn Error>> {
        Ok(keyring::Entry::new("FL.music", account)?)
    }

    /// Saves the password of an account.
    pub fn save(account: &str, password: &str) -> Result<(), Box<dyn Error>> {
        if is_allowed() {
            entry(account)?.set_password(password)?;
        }
        Ok(())
    }

    /// Reads the password of an account, if there is one.
    pub fn load(account: &str) -> Result<Option<String>, Box<dyn Error>> {
        if !is_allowed() {
            return Ok(None);
        }
        match entry(account)?.get_password() {
            Ok(password) => Ok(Some(password)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Forgets the password of an account.
    pub fn delete(account: &str) -> Result<(), Box<dyn Error>> {
        if is_allowed() {
            entry(account)?.delete_credential()?;
        }
        Ok(())
    }
}
