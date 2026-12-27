//! Only one copy of the app: opening it again shows the window of the one that is running.

use super::commands::{Command, Commands};
use crate::config;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::time::Duration;
use std::{io, thread};

/// Text that asks the running copy to show its window.
const GREETING: &[u8] = b"flmusic-raise";

/// Keeps other copies from starting while it's alive.
pub struct Instance {
    _lock: File,
}

impl Instance {
    /// Becomes the only copy, or asks the running one to show itself.
    ///
    /// Returns None if there is another copy.
    pub fn acquire(commands: &Commands) -> io::Result<Option<Self>> {
        let folder = config::config_dir();
        fs::create_dir_all(&folder)?;
        let port_file = folder.join("running.port");
        let options = OpenOptions::new().create(true).truncate(false).write(true).clone();
        let lock = options.open(folder.join("running.lock"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                if let Err(error) = greet(&fs::read_to_string(&port_file)?) {
                    eprintln!("The running copy doesn't answer: {error}");
                }
                return Ok(None);
            }
            Err(TryLockError::Error(error)) => return Err(error),
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        config::write_private(&port_file, listener.local_addr()?.port().to_string().as_bytes())?;
        let commands = commands.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if is_greeting(stream) {
                    commands.send(Command::Raise);
                }
            }
        });
        Ok(Some(Self { _lock: lock }))
    }
}

/// Asks the running copy to show itself.
fn greet(port: &str) -> io::Result<()> {
    let port: u16 = port.trim().parse().map_err(io::Error::other)?;
    TcpStream::connect((Ipv4Addr::LOCALHOST, port))?.write_all(GREETING)
}

/// Tells whether somebody that connected is another copy of the app.
fn is_greeting(mut stream: TcpStream) -> bool {
    let mut text = [0; GREETING.len()];
    stream.set_read_timeout(Some(Duration::from_secs(1))).is_ok()
        && stream.read_exact(&mut text).is_ok()
        && text == GREETING
}
