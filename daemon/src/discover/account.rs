//! The Soulseek account and the switch, kept in a file only the user can read.
//! The account is made up here: Soulseek registers a new name the first time it
//! signs in.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use soulseek_rs::{Client, ClientSettings, PeerAddress, SoulseekRs};

use crate::paths::{Kind, app_dir};

const ADJECTIVES: [&str; 10] =
    ["quiet", "warm", "analog", "deep", "crisp", "silver", "velvet", "neon", "mono", "clear"];
const NOUNS: [&str; 10] = ["vinyl", "tape", "groove", "chord", "wave", "sound", "track", "note", "echo", "press"];
const SEPARATORS: [&str; 3] = ["_", ".", ""];
/// New names to try when one is refused.
const ATTEMPTS: usize = 6;

#[derive(Debug, Clone, PartialEq)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct Saved {
    pub enabled: bool,
    pub credentials: Option<Credentials>,
}

pub fn path() -> Result<PathBuf> {
    Ok(app_dir(Kind::Config)?.join("soulseek.toml"))
}

/// A missing or unreadable file means switched off.
pub fn load(path: &Path) -> Saved {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let value = |key: &str| {
        text.lines().find_map(|line| {
            let (name, value) = line.split_once('=')?;
            (name.trim() == key).then(|| value.trim().trim_matches('"').to_string())
        })
    };
    Saved {
        enabled: value("enabled").as_deref() == Some("true"),
        credentials: value("username")
            .zip(value("password"))
            .map(|(username, password)| Credentials { username, password }),
    }
}

pub fn save(path: &Path, saved: &Saved) -> Result<()> {
    let mut text = format!("enabled = {}\n", saved.enabled);
    if let Some(c) = &saved.credentials {
        text += &format!("username = \"{}\"\npassword = \"{}\"\n", c.username, c.password);
    }
    std::fs::create_dir_all(path.parent().context("no config folder")?)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    // Windows has no file modes; the user's profile is private already.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    // The mode above only applies to a new file.
    #[cfg(unix)]
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    file.write_all(text.as_bytes())?;
    Ok(())
}

fn random(count: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![0; count];
    getrandom::fill(&mut bytes).map_err(|e| anyhow!("no random numbers: {e}"))?;
    Ok(bytes)
}

fn generate() -> Result<Credentials> {
    const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let pick = random(5)?;
    let number = u16::from_le_bytes([pick[3], pick[4]]) % 9000 + 100;
    let username = format!(
        "{}{}{}{number}",
        ADJECTIVES[usize::from(pick[0]) % ADJECTIVES.len()],
        SEPARATORS[usize::from(pick[1]) % SEPARATORS.len()],
        NOUNS[usize::from(pick[2]) % NOUNS.len()],
    );
    let password = random(22)?.iter().map(|&b| char::from(LETTERS[usize::from(b) % LETTERS.len()])).collect();
    Ok(Credentials { username, password })
}

/// Where to sign in and what to offer others once there.
pub struct Network {
    pub server: PeerAddress,
    pub listen_port: u16,
    pub shared: PathBuf,
}

/// Signs in with the saved account. Without one, or if the server no longer
/// accepts it, makes a new one, trying other names while they are taken.
pub fn sign_in(network: &Network, saved: Option<Credentials>) -> Result<(Client, Credentials)> {
    let mut saved = saved;
    for _ in 0..ATTEMPTS {
        let credentials = match saved.take() {
            Some(known) => known,
            None => generate()?,
        };
        let mut settings = ClientSettings::new(&credentials.username, &credentials.password);
        settings.server_address = network.server.clone();
        settings.listen_port = network.listen_port;
        settings.shared_directories = vec![network.shared.to_string_lossy().into_owned()];
        let mut client = Client::with_settings(settings);
        client.connect().context("cannot connect to Soulseek")?;
        match client.login() {
            Ok(true) => return Ok((client, credentials)),
            Ok(false) | Err(SoulseekRs::AuthenticationFailed) => {}
            Err(SoulseekRs::LoginRejected { reason, .. }) if reason == "INVALIDPASS" || reason == "INVALIDUSERNAME" => {
            }
            Err(e) => bail!("cannot sign in to Soulseek: {e}"),
        }
    }
    bail!("Soulseek refused every account name tried")
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc;

    use super::*;

    /// Answers one sign-in, and passes on the name that was asked for.
    fn answer(mut stream: TcpStream, accept: bool, names: &mpsc::Sender<String>) {
        let mut length = [0; 4];
        stream.read_exact(&mut length).unwrap();
        let mut request = vec![0; u32::from_le_bytes(length) as usize];
        stream.read_exact(&mut request).unwrap();
        // Code, then the name as a length and its bytes.
        let size = u32::from_le_bytes(request[4..8].try_into().unwrap()) as usize;
        names.send(String::from_utf8(request[8..8 + size].to_vec()).unwrap()).unwrap();
        let string = |text: &str| [&(text.len() as u32).to_le_bytes(), text.as_bytes()].concat();
        let mut reply = 1u32.to_le_bytes().to_vec();
        reply.push(u8::from(accept));
        reply.extend(string(if accept { "hello" } else { "INVALIDPASS" }));
        stream.write_all(&[&(reply.len() as u32).to_le_bytes(), &reply[..]].concat()).unwrap();
        // Held open until the client leaves.
        std::thread::spawn(move || std::io::copy(&mut stream, &mut std::io::sink()));
    }

    #[test]
    fn a_refused_name_is_replaced_by_a_new_one() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let (names, asked) = mpsc::channel();
        std::thread::spawn(move || {
            for (index, stream) in server.incoming().enumerate() {
                answer(stream.unwrap(), index > 0, &names);
            }
        });
        let network = Network {
            server: PeerAddress::new("127.0.0.1".into(), port),
            listen_port: 0,
            shared: std::env::temp_dir().join("omamusic-no-such-share"),
        };
        let old = Credentials { username: "taken".into(), password: "secret".into() };
        let (_client, new) = sign_in(&network, Some(old)).unwrap();
        assert_eq!(asked.recv().unwrap(), "taken");
        assert_eq!(asked.recv().unwrap(), new.username);
        assert_eq!(new.password.len(), 22);
    }

    #[test]
    fn the_account_is_kept_private() {
        let file = std::env::temp_dir().join(format!("omamusic-account-{}/soulseek.toml", std::process::id()));
        assert_eq!(load(&file), Saved::default());
        let saved = Saved { enabled: true, credentials: Some(generate().unwrap()) };
        save(&file, &saved).unwrap();
        assert_eq!(load(&file), saved);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }
}
