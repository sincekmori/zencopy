//! Updates, the quiet way. The app looks for a newer version when it starts
//! and once a day, downloads it in the background and keeps it on disk. The
//! next start of the app installs what is kept and goes on as the new
//! version: nothing is asked of the user, and the About window offers the
//! restart to whoever does not want to wait for one. An install ends the
//! running app — on Windows the installer closes it, and shows nothing of
//! itself (`installMode` in tauri.conf.json) — so it is left to the start,
//! when nothing is under way. Where an install asks for a password (a
//! deb or an rpm on Linux), it waits for the About window's button.
//!
//! Looking, downloading, verifying and installing are the updater plugin's,
//! and so is taking up at one start what was downloaded before it
//! (`restore_update`). What there is to say of it all is held here, for the
//! tray and for the windows (`update-state`; src/lib/updater.ts).

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::{OrLog, lock, off_runtime};

/// A newer version, as far as the app has come with it. Mirrored by
/// `UpdateStatusSchema` in src/lib/updater.ts.
#[derive(Clone, PartialEq, Serialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
enum Offer {
    None,
    /// Found. Its download is under way — or failed, and is made again at
    /// the next look.
    Available {
        version: String,
    },
    /// Kept on disk: the next start of the app installs it.
    Ready {
        version: String,
    },
    Installing {
        version: String,
    },
}

impl Offer {
    fn version(&self) -> Option<&str> {
        match self {
            Offer::None => None,
            Offer::Available { version }
            | Offer::Ready { version }
            | Offer::Installing { version } => Some(version),
        }
    }
}

/// How the last look went: the About window's answer to "is there an
/// update?" for as long as none is on offer.
#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Look {
    Idle,
    Checking,
    UpToDate,
    Failed,
}

/// What there is to say of the app's update.
#[derive(Clone, PartialEq, Serialize)]
pub(crate) struct Status {
    update: Offer,
    check: Look,
}

static STATUS: Mutex<Status> = Mutex::new(Status {
    update: Offer::None,
    check: Look::Idle,
});

/// One look at a time: the daily one, the About window's, and the download
/// that a restart asked for at once waits for.
static LOOKING: Mutex<()> = Mutex::new(());

/// Change what there is to say, and say it where that changed anything: the
/// tray has its update item for as long as a version is on offer, and every
/// window hears `update-state`.
fn say(app: &AppHandle, change: impl FnOnce(&mut Status)) {
    let (before, now) = {
        // Let go before the tray menu is built: its builder reads this too.
        let mut status = lock(&STATUS);
        let before = status.clone();
        change(&mut status);
        (before, status.clone())
    };
    if now == before {
        return;
    }
    if now.update.version() != before.update.version() {
        crate::relabel_tray(app, crate::tray::app_locale(app), "update state change");
    }
    app.emit("update-state", &now).or_log("emit update-state");
}

/// The version on offer, for the tray's update item.
pub(crate) fn offered_version() -> Option<String> {
    lock(&STATUS).update.version().map(str::to_owned)
}

/// What there is to say of the app's update, for a window that loads after
/// it was said; what changes from then on rides the `update-state` event.
#[tauri::command]
pub(crate) fn update_state() -> Status {
    lock(&STATUS).clone()
}

/// Dev-only: `ZENCOPY_FAKE_UPDATE=9.9.9 bun tauri dev` shows the whole update
/// surface — the About window's button, the tray's item, the popup's hint —
/// without a published release. An installed app does not read it.
fn fake() -> Option<String> {
    if tauri::is_dev() {
        std::env::var("ZENCOPY_FAKE_UPDATE").ok()
    } else {
        None
    }
}

/// Where a downloaded update is kept until a start of the app installs it:
/// the package as it came, the release it belongs to as the plugin read it,
/// and the version that a start has tried to install.
struct Kept {
    dir: PathBuf,
}

impl Kept {
    fn of(app: &AppHandle) -> Result<Self, String> {
        let cache = app
            .path()
            .app_cache_dir()
            .map_err(|error| error.to_string())?;
        Ok(Self {
            dir: cache.join("update"),
        })
    }

    fn package(&self) -> PathBuf {
        self.dir.join("package")
    }

    fn release(&self) -> PathBuf {
        self.dir.join("release.json")
    }

    fn tried(&self) -> PathBuf {
        self.dir.join("tried")
    }

    /// Keep a downloaded update. The release goes first and comes last: it
    /// is what says that an update is kept, whole.
    fn keep(&self, update: &Update, package: &[u8]) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        match std::fs::remove_file(self.release()) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        std::fs::write(self.package(), package)?;
        std::fs::write(self.release(), update.raw_json.to_string())
    }

    /// The update that is kept, with its package, if it still is one: newer
    /// than the app as it runs, and signed for the version it says it is.
    /// Whatever else is there is let go of — an update that was installed
    /// among it.
    fn restore(&self, app: &AppHandle) -> Option<(Update, Vec<u8>)> {
        let release = std::fs::read_to_string(self.release()).ok()?;
        let restored = (|| -> Result<Option<(Update, Vec<u8>)>, String> {
            let release = serde_json::from_str(&release).map_err(|error| error.to_string())?;
            let update = app
                .updater()
                .and_then(|updater| updater.restore_update(release))
                .map_err(|error| error.to_string())?;
            let Some(update) = update else {
                return Ok(None);
            };
            let package = std::fs::read(self.package()).map_err(|error| error.to_string())?;
            update.verify(&package).map_err(|error| error.to_string())?;
            Ok(Some((update, package)))
        })();
        match restored {
            Ok(Some(kept)) => return Some(kept),
            Ok(None) => {}
            Err(error) => log::warn!("the kept update is let go of: {error}"),
        }
        match std::fs::remove_dir_all(&self.dir) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                log::warn!("letting go of the kept update failed: {error}");
            }
            _ => {}
        }
        None
    }

    /// Whether a start may install `version` by itself: it may once. Where
    /// the installer comes to nothing — which, on Windows, the app that
    /// started it does not live to see — the next start leaves that version
    /// to the About window rather than end the app at every start.
    fn try_once(&self, version: &str) -> bool {
        if std::fs::read_to_string(self.tried()).is_ok_and(|tried| tried == version) {
            return false;
        }
        match std::fs::write(self.tried(), version) {
            Ok(()) => true,
            Err(error) => {
                log::warn!("noting the try to install v{version} failed: {error}");
                false
            }
        }
    }
}

/// Install an update and go on as the new version. On Windows the installer
/// is started and the app ends in there; elsewhere the new version is on
/// disk when this comes back, and a restart runs it.
fn install(app: &AppHandle, update: &Update, package: &[u8]) -> Result<(), String> {
    log::info!("installing v{}", update.version);
    update.install(package).map_err(|error| error.to_string())?;
    app.restart();
}

/// What an install leaves behind on Windows: the plugin runs the installer
/// from a folder of its own in the temp dir (`<app>-<version>-updater-…`),
/// and nothing removes it, since the app has ended by the time the installer
/// is done. A start removes the folders of earlier installs. The one of an
/// install that has only just restarted the app may still be held by its
/// installer: that one goes at the next start.
#[cfg(any(windows, test))]
fn clear_installers(temp: &std::path::Path, app_name: &str) {
    let entries = match std::fs::read_dir(temp) {
        Ok(entries) => entries,
        Err(error) => {
            log::warn!("the temp dir cannot be looked through for earlier installs: {error}");
            return;
        }
    };
    let ours = format!("{app_name}-");
    for entry in entries.flatten() {
        let installer = entry.file_name().to_str().is_some_and(|name| {
            name.strip_prefix(&ours)
                .is_some_and(|rest| rest.contains("-updater-"))
        });
        if installer {
            std::fs::remove_dir_all(entry.path()).or_log("remove the folder of an earlier install");
        }
    }
}

/// Whether an install asks nothing of the user. A package of the system's —
/// a deb, an rpm — is installed with the administrator's password, which a
/// dialog asks for: nothing a start of the app may bring up by itself.
fn installs_quietly() -> bool {
    use tauri::utils::config::BundleType;
    !matches!(
        tauri::utils::platform::bundle_type(),
        Some(BundleType::Deb | BundleType::Rpm)
    )
}

/// Install the update that is kept, at the start of the app. A dev build
/// installs nothing: its files are a build's, not an installed app's.
fn install_kept(app: &AppHandle) {
    if tauri::is_dev() {
        return;
    }
    let kept = match Kept::of(app) {
        Ok(kept) => kept,
        Err(error) => {
            log::warn!("no place to keep an update in: {error}");
            return;
        }
    };
    let Some((update, package)) = kept.restore(app) else {
        return;
    };
    let version = update.version.clone();
    if !installs_quietly() {
        say(app, |status| status.update = Offer::Ready { version });
        return;
    }
    if !kept.try_once(&version) {
        log::warn!("v{version} is kept and was not installed by a start: left to the About window");
        say(app, |status| status.update = Offer::Ready { version });
        return;
    }
    say(app, |status| {
        status.update = Offer::Installing {
            version: version.clone(),
        };
    });
    if let Err(error) = install(app, &update, &package) {
        log::error!("installing the kept v{version} failed: {error}");
        say(app, |status| status.update = Offer::Ready { version });
    }
}

/// Download an update and keep it.
fn fetch(update: &Update, kept: &Kept) -> Result<(), String> {
    let package = tauri::async_runtime::block_on(update.download(|_, _| {}, || {}))
        .map_err(|error| error.to_string())?;
    kept.keep(update, &package)
        .map_err(|error| error.to_string())
}

/// Look for a newer version, and download and keep it where there is one.
fn look(app: &AppHandle) {
    say(app, |status| status.check = Look::Checking);
    if let Some(version) = fake() {
        if lock(&STATUS).update == Offer::None {
            log::info!("dev fake update: v{version} on offer");
            let found = version.clone();
            say(app, |status| {
                status.check = Look::Idle;
                status.update = Offer::Available { version: found };
            });
            std::thread::sleep(Duration::from_secs(4));
            say(app, |status| status.update = Offer::Ready { version });
        }
        say(app, |status| status.check = Look::Idle);
        return;
    }
    let found = tauri::async_runtime::block_on(async { app.updater()?.check().await });
    let update = match found {
        Ok(Some(update)) => update,
        Ok(None) => {
            say(app, |status| status.check = Look::UpToDate);
            return;
        }
        Err(error) => {
            // Expected offline, and before a first release.
            log::warn!("looking for an update failed: {error}");
            say(app, |status| status.check = Look::Failed);
            return;
        }
    };
    let version = update.version.clone();
    let kept = match Kept::of(app) {
        Ok(kept) => kept,
        Err(error) => {
            log::warn!("no place to keep an update in: {error}");
            say(app, |status| status.check = Look::Failed);
            return;
        }
    };
    // What is kept is this version already: there is nothing to download.
    let have = kept
        .restore(app)
        .is_some_and(|(kept, _)| kept.version == version);
    if !have {
        log::info!("update available: v{version}");
        let found = version.clone();
        // A found update takes over the About window's row; the look steps aside.
        say(app, |status| {
            status.check = Look::Idle;
            status.update = Offer::Available { version: found };
        });
        // A dev build takes nothing in.
        if tauri::is_dev() {
            return;
        }
        if let Err(error) = fetch(&update, &kept) {
            log::warn!(
                "v{version}: the download failed, and is made again at the next look: {error}"
            );
            return;
        }
        log::info!("v{version} is downloaded: the next start of the app installs it");
    }
    say(app, |status| {
        status.check = Look::Idle;
        status.update = Offer::Ready { version };
    });
}

/// Look, unless a look or an install is under way.
fn look_now(app: &AppHandle) {
    if matches!(lock(&STATUS).update, Offer::Installing { .. }) {
        return;
    }
    if let Ok(_one) = LOOKING.try_lock() {
        look(app);
    }
}

/// See to updates for as long as the app runs: install the one that is kept
/// first, then look for a newer version now and once a day, on a thread of
/// its own.
pub(crate) fn start(app: &AppHandle) {
    let app = app.clone();
    let mut started = false;
    crate::every_day("updates", move || {
        if !std::mem::replace(&mut started, true) {
            #[cfg(windows)]
            clear_installers(&std::env::temp_dir(), &app.package_info().name);
            install_kept(&app);
        }
        look_now(&app);
    })
    .or_log("start seeing to updates");
}

/// Look for an update now: the About window asks as it opens, and by its
/// button. A look that is under way is the answer.
#[tauri::command]
pub(crate) async fn check_update(app: AppHandle) -> Result<(), String> {
    off_runtime(move || look_now(&app)).await
}

/// The update on offer with its package: what is kept, or — where the
/// download in the background has not come through — what is downloaded
/// now, after the look that may be under way.
fn package_now(app: &AppHandle, kept: &Kept) -> Result<(Update, Vec<u8>), String> {
    if let Some(found) = kept.restore(app) {
        return Ok(found);
    }
    let _one = lock(&LOOKING);
    if let Some(found) = kept.restore(app) {
        return Ok(found);
    }
    let update = tauri::async_runtime::block_on(async { app.updater()?.check().await })
        .map_err(|error| error.to_string())?
        .ok_or("no update is on offer any more")?;
    fetch(&update, kept)?;
    kept.restore(app)
        .ok_or_else(|| "the download was not kept".to_string())
}

/// Install the update on offer now and go on as the new version: the About
/// window's button, for whoever does not wait for the next start.
fn install_now(app: &AppHandle) {
    let (Offer::Available { version } | Offer::Ready { version }) = lock(&STATUS).update.clone()
    else {
        return;
    };
    let installing = Offer::Installing {
        version: version.clone(),
    };
    say(app, |status| status.update = installing.clone());
    if fake().is_some() {
        std::thread::sleep(Duration::from_millis(1500));
        log::info!("dev fake update: install simulated, resetting");
        say(app, |status| status.update = Offer::None);
        return;
    }
    let installed = if tauri::is_dev() {
        Err("a dev build installs nothing".to_string())
    } else {
        Kept::of(app).and_then(|kept| {
            let (update, package) = package_now(app, &kept)?;
            // The look that was waited for has had its say meanwhile.
            say(app, |status| status.update = installing);
            install(app, &update, &package)
        })
    };
    if let Err(error) = installed {
        log::error!("installing v{version} failed: {error}");
        let kept = Kept::of(app).is_ok_and(|kept| kept.restore(app).is_some());
        say(app, |status| {
            status.update = if kept {
                Offer::Ready { version }
            } else {
                Offer::Available { version }
            };
        });
    }
}

/// Install the update on offer now: see `install_now`. It waits on the
/// network and for the installer, where it holds up no other command.
#[tauri::command]
pub(crate) async fn install_update(app: AppHandle) -> Result<(), String> {
    off_runtime(move || install_now(&app)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the windows are told, to the letter: src/lib/updater.ts reads it
    /// by `UpdateStatusSchema`.
    #[test]
    fn the_status_is_said_as_the_windows_read_it() {
        let status = Status {
            update: Offer::Ready {
                version: "1.2.3".to_string(),
            },
            check: Look::UpToDate,
        };
        assert_eq!(
            serde_json::to_string(&status).unwrap(),
            r#"{"update":{"phase":"ready","version":"1.2.3"},"check":"upToDate"}"#
        );
        let nothing = Status {
            update: Offer::None,
            check: Look::Idle,
        };
        assert_eq!(
            serde_json::to_string(&nothing).unwrap(),
            r#"{"update":{"phase":"none"},"check":"idle"}"#
        );
    }

    #[test]
    fn the_folders_of_earlier_installs_are_removed_and_nothing_else() {
        let temp = std::env::temp_dir().join(format!("zencopy-installers-{}", std::process::id()));
        let left = temp.join("ZenCopy-0.21.1-updater-n0hqbs");
        let another_apps = temp.join("ZenCopyTrial-0.21.1-updater-hSgndz");
        let something_else = temp.join("ZenCopy-notes");
        for dir in [&left, &another_apps, &something_else] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(left.join("ZenCopy-0.21.1-installer.exe"), "installer").unwrap();
        clear_installers(&temp, "ZenCopy");
        assert!(!left.exists());
        assert!(another_apps.exists());
        assert!(something_else.exists());
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn a_start_tries_to_install_a_version_once() {
        let dir = std::env::temp_dir().join(format!("zencopy-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let kept = Kept { dir: dir.clone() };
        assert!(kept.try_once("1.2.3"));
        assert!(!kept.try_once("1.2.3"));
        assert!(kept.try_once("1.2.4"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
