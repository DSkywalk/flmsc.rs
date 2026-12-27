//! Updates from a private GitHub repository, like the Android app.
//!
//! The repository and its read-only token are set when the app is built (`FLMUSIC_UPDATE_TOKEN`);
//! without a token there are no updates.

use crate::api::client::new_agent;
use crate::config;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::error::Error;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Command;
use std::{env, fs};

/// Version that is running.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const REPOSITORY: &str = match option_env!("FLMUSIC_UPDATE_REPO") {
    Some(repository) => repository,
    None => "DSkywalk/flmsc-desktop",
};
const TOKEN: Option<&str> = option_env!("FLMUSIC_UPDATE_TOKEN");
const API: &str = match option_env!("FLMUSIC_UPDATE_API") {
    Some(address) => address,
    None => "https://api.github.com",
};

/// Seconds between automatic checks.
const CHECK_INTERVAL: i64 = 24 * 60 * 60;

/// Codes of pkexec when the password dialog is closed or the password is wrong.
const CANCELLED: [i32; 2] = [126, 127];

/// One file of a release. `url` is the one of the API, the only valid one in private repositories.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub digest: Option<String>,
}

/// Fields of a release that are used.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Release {
    assets: Vec<Asset>,
    body: Option<String>,
    draft: bool,
    prerelease: bool,
    tag_name: String,
}

/// A newer version that can be downloaded.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Update {
    pub asset: Asset,
    pub notes: String,
    pub version: String,
}

/// Splits a version into its numbers and the text after the first "-".
fn parse_version(version: &str) -> (Vec<u32>, &str) {
    let clean = version.trim().trim_start_matches(['v', 'V']);
    let (core, suffix) = clean.split_once('-').unwrap_or((clean, ""));
    (core.split('.').map(|part| part.parse().unwrap_or(0)).collect(), suffix)
}

/// Tells whether a version is newer than another: numbers first, then a release beats its own
/// pre-releases.
fn is_newer(candidate: &str, current: &str) -> bool {
    let ((mut a, a_suffix), (mut b, b_suffix)) = (parse_version(candidate), parse_version(current));
    let length = a.len().max(b.len());
    a.resize(length, 0);
    b.resize(length, 0);
    if a != b {
        return a > b;
    }
    match (a_suffix.is_empty(), b_suffix.is_empty()) {
        (true, true) | (false, true) => false,
        (true, false) => true,
        (false, false) => a_suffix > b_suffix,
    }
}

/// Chooses the package of a release for an architecture ("x86_64", "aarch64"...).
fn pick_package<'a>(assets: &'a [Asset], arch: &str) -> Option<&'a Asset> {
    let names: &[&str] = match arch {
        "x86_64" => &["amd64", "x64", "x86_64"],
        "aarch64" => &["arm64", "aarch64"],
        other => &[other],
    };
    assets.iter().find(|asset| {
        let file = asset.name.to_lowercase();
        file.ends_with(".deb") && names.iter().any(|name| file.contains(&format!("-{name}.")))
    })
}

/// Turns the latest release into an update for this computer, if it's newer.
fn get_update(release: &Release, current: &str, arch: &str) -> Option<Update> {
    if release.draft || release.prerelease || !is_newer(&release.tag_name, current) {
        return None;
    }
    Some(Update {
        asset: pick_package(&release.assets, arch)?.clone(),
        notes: release.body.as_deref().unwrap_or_default().trim().to_owned(),
        version: release.tag_name.trim().trim_start_matches(['v', 'V']).to_owned(),
    })
}

/// Whether this copy of the app can update itself.
pub fn is_configured() -> bool {
    TOKEN.is_some_and(|token| !token.is_empty()) && cfg!(target_os = "linux")
}

/// Whether it's time to look for updates again.
///
/// * `last` - Moment of the last search, in Unix seconds.
pub fn is_due(last: i64, now: i64) -> bool {
    is_configured() && !(0..CHECK_INTERVAL).contains(&(now - last))
}

/// Folder of the downloaded packages.
fn folder() -> PathBuf {
    config::cache_dir().join("updates")
}

/// File that remembers the update found by the last check.
fn memory() -> PathBuf {
    config::config_dir().join("update.json")
}

/// Update found by the last check, unless it's already installed.
pub fn known_update() -> Option<Update> {
    let content = fs::read(memory()).ok()?;
    let update: Update = serde_json::from_slice(&content).ok()?;
    if is_configured() && is_newer(&update.version, VERSION) {
        return Some(update);
    }
    // The package is big and useless once it's installed; it may not exist.
    _ = fs::remove_dir_all(folder());
    None
}

/// Starts a request to GitHub.
fn request(url: &str, accept: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
    new_agent()
        .get(url)
        .header("Accept", accept)
        .header("Authorization", format!("Bearer {}", TOKEN.unwrap_or_default()))
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header("User-Agent", "FL.music")
}

/// Asks GitHub for the latest version and remembers it if it's newer than this one.
pub fn check() -> Result<Option<Update>, Box<dyn Error + Send + Sync>> {
    let url = format!("{API}/repos/{REPOSITORY}/releases/latest");
    let mut response = request(&url, "application/vnd.github+json").call()?;
    let update = match response.status().as_u16() {
        200 => get_update(&response.body_mut().read_json::<Release>()?, VERSION, env::consts::ARCH),
        // Nothing has been published yet.
        404 => None,
        code => return Err(format!("GitHub answered HTTP {code}").into()),
    };
    match &update {
        Some(update) => config::write_private(&memory(), &serde_json::to_vec(update)?)?,
        // It may not exist.
        None => _ = fs::remove_file(memory()),
    }
    Ok(update)
}

/// Downloads the package of an update and verifies that it's complete.
///
/// * `on_progress` - Receives the percentage downloaded.
pub fn download(
    update: &Update,
    mut on_progress: impl FnMut(u32),
) -> Result<PathBuf, Box<dyn Error + Send + Sync>> {
    // Only one package at a time; the folder may not exist.
    _ = fs::remove_dir_all(folder());
    fs::create_dir_all(folder())?;
    let target = folder().join(format!("flmusic-{}.deb", update.version));
    let partial = target.with_extension("part");

    // The address redirects to a storage; the token isn't sent there.
    let mut response = request(&update.asset.url, "application/octet-stream").call()?;
                if !response.status().is_success() {
        return Err(format!("download failed: HTTP {}", response.status()).into());
    }
    let total = response.body().content_length().unwrap_or(update.asset.size).max(1);
    let mut reader = response.body_mut().as_reader();
    let mut file = fs::File::create(&partial)?;
    let (mut hash, mut buffer, mut done) = (Sha256::new(), vec![0; 64 * 1024], 0_u64);
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
        file.write_all(&buffer[..count])?;
        done += count as u64;
        on_progress((done * 100 / total).min(100) as u32);
    }
    file.sync_all()?;
    let found: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    let expected = update.asset.digest.as_deref().map(|text| text.trim_start_matches("sha256:"));
    if expected.is_some_and(|expected| expected != found) {
        return Err("the downloaded package is damaged".into());
    }
    fs::rename(&partial, &target)?;
    Ok(target)
}


/// Installs a package with the password dialog of the system.
///
/// Returns false if the user closed the dialog.
pub fn install(package: &PathBuf) -> Result<bool, Box<dyn Error + Send + Sync>> {
    let output = Command::new("pkexec")
        .args(["apt-get", "install", "-y", "-o", "DPkg::Lock::Timeout=60"])
        .arg(package)
        .output()?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(code) if CANCELLED.contains(&code) => Ok(false),
        code => {
            let reason = String::from_utf8_lossy(&output.stderr);
            Err(format!("the installer ended with code {code:?}: {reason}").into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// File of a release with only a name.
    fn asset(name: &str) -> Asset {
        Asset { name: name.into(), ..Asset::default() }
    }

    #[test]
    fn compares_versions_by_their_numbers() {
        assert!(is_newer("v1.10.0", "1.9.9"));
        assert!(!is_newer("1.2", "1.2.0"));
        assert!(!is_newer("1.0.0", "1.0.1"));
    }

    #[test]
    fn a_release_beats_its_own_pre_releases() {
        assert!(is_newer("1.2.0", "1.2.0-beta1"));
        assert!(!is_newer("1.2.0-beta1", "1.2.0"));
        assert!(is_newer("1.2.0-beta2", "1.2.0-beta1"));
    }

    #[test]
    fn picks_the_package_of_the_computer() {
        let assets = [
            asset("SHA256SUMS.txt"),
            asset("fl-music-v1.1.0-arm64.deb"),
            asset("fl-music-v1.1.0-amd64.deb"),
        ];
        let name = |arch| pick_package(&assets, arch).map(|asset| asset.name.as_str());
        assert_eq!(name("x86_64"), Some("fl-music-v1.1.0-amd64.deb"));
        assert_eq!(name("aarch64"), Some("fl-music-v1.1.0-arm64.deb"));
        assert_eq!(name("x86"), None);
    }

    #[test]
    fn ignores_what_cannot_be_installed() {
        let release = Release {
            assets: vec![asset("fl-music-v1.1.0-amd64.deb")],
            tag_name: "v1.1.0".into(),
            ..Release::default()
        };
        let version = |release: &Release, current| {
            get_update(release, current, "x86_64").map(|update| update.version)
        };
        assert_eq!(version(&release, "1.0.0").as_deref(), Some("1.1.0"));
        assert_eq!(version(&Release { draft: true, ..release.clone() }, "1.0.0"), None);
        assert_eq!(version(&Release { prerelease: true, ..release.clone() }, "1.0.0"), None);
        assert_eq!(version(&release, "1.1.0"), None);
        assert_eq!(version(&Release { assets: vec![], ..release }, "1.0.0"), None);
    }
}
