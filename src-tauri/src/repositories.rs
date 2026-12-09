//! Repositories: a Git repository as a place prompt folders come from.
//!
//! A repository you added is read as a folder: the app keeps a copy of its
//! newest state — a clone one commit deep, so none of its history — in a
//! folder of its own beside the app's other data, and that copy is a folder
//! prompt folders are looked for in like any you added (`Root::copy` in
//! folders.rs, which also keeps the list). Here is the copy: where it is, how
//! it is made and brought up to date, when, and how it goes.
//!
//! The work is the computer's own `git`'s. The app runs it and knows nothing
//! of hosts, protocols or sign-ins, so a repository that git can read here is
//! one the app can read — with the keys and the credential helper the user's
//! git already has — and no library for it is built into the app. Where there
//! is no git, a repository cannot be added, and the attempt says so.
//!
//! A copy is the repository's, not the user's: bringing it up to date makes
//! its files what the repository holds, whatever was changed in them here.
//! So nothing in a copy is changed from the app — what would write into one
//! refuses (`library::prompt_folder`, `prompts::in_a_file`), and the settings
//! window, which is told so with each folder and prompt, offers a copy's
//! prompts to read and its rules to switch.

use crate::config::remove_dir_sparing;
use crate::folders::{as_file_name, is_path_part, roots};
use crate::{OrLog, library, lock, off_runtime};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use tauri::Manager;

/// The folder the copies are kept in: `repositories/` among the data the app
/// keeps for this computer alone. On Windows that is the local AppData — a
/// copy is made anew from its repository wherever it is missing, so it has
/// no business in the part of a profile that roams, and git's many small
/// files would be at work on a file share there.
pub(crate) fn copies(handle: &tauri::AppHandle) -> Option<PathBuf> {
    let data = handle.path().app_local_data_dir().ok()?;
    Some(data.join("repositories"))
}

/// What the repository at `address` is called, where one line says it — the
/// settings window, under the name of its folder: its host and path, with a
/// `/` between their parts (`example.com/team/prompts`). How the repository
/// is reached — the scheme, who signs in and with what — is no part of it,
/// and each part is a name a folder can have, since the copy is kept by it
/// (`copy_of`). A path on this computer is taken by its parts as well,
/// whichever way Windows writes it (`C:\work\prompts`, `C:/work/prompts`).
/// `None` for an address with nothing to call it by.
pub(crate) fn name_of(address: &str) -> Option<String> {
    // After the scheme, where there is one, and after who signs in: what
    // comes before the last `@` ahead of the path (`git@host:team/prompts`,
    // `https://name@host/team/prompts`).
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let ahead = &rest[..rest.find('/').unwrap_or(rest.len())];
    let rest = ahead.rfind('@').map_or(rest, |at| &rest[at + 1..]);
    let rest = rest.trim_end_matches(['/', '\\']);
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    let parts: Vec<String> = rest
        .split(['/', ':', '\\'])
        .map(as_file_name)
        .filter(|part| is_path_part(part))
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Where under `copies` the copy of the repository at `address` is kept: a
/// folder for each part of its name (`name_of`). So one repository reached
/// two ways is one copy, the settings store never says where a copy is, and
/// the folders are named what tells the repository apart on screen
/// (`folders::titles`).
pub(crate) fn copy_of(copies: &Path, address: &str) -> Option<PathBuf> {
    let name = name_of(address)?;
    Some(copies.join(name.split('/').collect::<PathBuf>()))
}

/// How long one run of git may take before it is stopped. A repository of
/// prompts is copied in seconds; what takes longer is a question on the
/// screen — the system asking whether git may use a sign-in it keeps — and
/// that is a person's to answer, who needs the time.
const PATIENCE: Duration = Duration::from_secs(120);

/// Why git failed, from what it said: its lines up to the first empty one,
/// as one line — below that it gives advice ("Please make sure you have the
/// correct access rights…"). Git leaves a name and a password out of an
/// address it quotes.
fn reason(said: &str) -> String {
    let lines: Vec<&str> = said
        .lines()
        .map(str::trim)
        .skip_while(|line| line.is_empty())
        .take_while(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        "git failed, and did not say why".to_string()
    } else {
        lines.join(" ")
    }
}

/// CREATE_NO_WINDOW: git is a console program, and so is taskkill, and
/// Windows opens a console window for one that a window's program starts.
#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

/// Stop a run of git that is not waited for any longer, with everything it
/// started. Git starts other programs — what talks to a server over http is
/// one of its own, and on Windows the git on the PATH is itself only a
/// wrapper that starts git — and stopped alone it leaves them running until
/// the server lets go (seen on Windows 11 and on macOS, 2026-12-10). So they
/// are stopped together: on Windows the tree under git, by the system's own
/// tool, while git, by which the tree is found, is still there; elsewhere
/// the process group that git was started as the head of (`run`), by the
/// system call itself. Never by the `kill` program: what that makes of a
/// negative number is its version's to say, and the `kill` of procps 3.3.17
/// signals its caller's own process group for one of several digits, that of
/// 4.0.2 to 4.0.4 every process of the user (their sources, and each one's
/// reading of the arguments run on glibc, 2026-12-10) — the app itself, or
/// the whole session.
fn stop(git: &mut Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        Command::new("taskkill")
            .args(["/PID", &git.id().to_string(), "/T", "/F"])
            .creation_flags(NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .or_log("stop what git started");
    }
    #[cfg(unix)]
    match libc::pid_t::try_from(git.id()) {
        // The group 0 is the caller's own and 1 is everybody: no child's.
        Ok(group) if group > 1 => {
            // SAFETY: killpg takes two integers and touches no memory. The
            // group is git's own, and git, not waited for yet, still holds
            // the id that names it.
            let stopped = match unsafe { libc::killpg(group, libc::SIGKILL) } {
                0 => Ok(()),
                _ => Err(std::io::Error::last_os_error()),
            };
            stopped.or_log("stop what git started");
        }
        group => log::warn!("git's process id names no group to stop: {group:?}"),
    }
    git.kill().or_log("stop git");
    git.wait().or_log("wait for git to stop");
}

/// Run `git` — the program with its arguments — and wait for it, `patience`
/// at most. It has no terminal to ask on, so what it would ask there is a
/// failure, said at once. A failure comes back as git's own reason
/// (`reason`).
fn run(git: &mut Command, patience: Duration) -> Result<(), String> {
    use std::io::Read;

    git.env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        git.creation_flags(NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;

        // The head of a process group of its own: what `stop` stops.
        git.process_group(0);
    }
    let mut git = git
        .spawn()
        .map_err(|error| format!("git cannot be run ({error})"))?;
    // What git says is read as it comes: a pipe nobody reads fills up, and
    // git would wait on it.
    let said = git.stderr.take();
    let hear = move || {
        let mut text = String::new();
        if let Some(mut said) = said {
            said.read_to_string(&mut text).or_log("read what git said");
        }
        text
    };
    let heard = match std::thread::Builder::new()
        .name("git".to_string())
        .spawn(hear)
    {
        Ok(heard) => heard,
        Err(error) => {
            stop(&mut git);
            return Err(format!("no thread to hear git on ({error})"));
        }
    };
    let began = Instant::now();
    let status = loop {
        match git.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if began.elapsed() < patience => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => {
                stop(&mut git);
                return Err(format!(
                    "git did not finish within {} seconds, and was stopped",
                    patience.as_secs()
                ));
            }
            Err(error) => return Err(format!("git cannot be waited for ({error})")),
        }
    };
    if status.success() {
        return Ok(());
    }
    Err(reason(&heard.join().unwrap_or_default()))
}

/// One run of git at a time: a copy that is being made or brought up to
/// date is nobody else's to touch meanwhile — not a second update of it, and
/// not its removal.
static WORKING: Mutex<()> = Mutex::new(());

/// Why each copy that could not be brought up to date the last time could
/// not (`stale`). Kept for as long as the app runs: every start tries anew.
static STALE: Mutex<BTreeMap<PathBuf, String>> = Mutex::new(BTreeMap::new());

/// Why the copy at `dir` is not the newest state of its repository as far
/// as the app knows, if it is not: the last time it was to be brought up to
/// date, git failed, with this reason. The settings window says so on the
/// copy's row, until an update goes through.
pub(crate) fn stale(dir: &Path) -> Option<String> {
    lock(&STALE).get(dir).cloned()
}

/// See to it that the folder at `dir` is the copy of the newest state of
/// the repository at `address`: made where there is none, brought up to date
/// where there is one. Only that state is fetched, each time (`--depth 1`),
/// and it is the repository's HEAD wherever that points by now, so a default
/// branch that is renamed is followed. A file of the repository's that was
/// changed in the copy is the repository's again afterwards. How it went is
/// remembered for the copy's row (`stale`).
///
/// The address follows `--` wherever it is given, so it is an address
/// whatever it begins with, never an option. And an update names the copy's
/// own `.git`: left to look for a repository, git would take the one the
/// app's data may happen to lie in, and reset that.
pub(crate) fn bring(address: &str, dir: &Path) -> Result<(), String> {
    let _working = lock(&WORKING);
    let own = dir.join(".git");
    let copy = || {
        let mut git = Command::new("git");
        git.arg("--git-dir").arg(&own).arg("--work-tree").arg(dir);
        git
    };
    let brought = if own.is_dir() {
        let fetch = ["fetch", "--quiet", "--depth", "1", "--", address, "HEAD"];
        let reset = ["reset", "--quiet", "--hard", "FETCH_HEAD"];
        run(copy().args(fetch), PATIENCE).and_then(|()| run(copy().args(reset), PATIENCE))
    } else {
        let clone = ["clone", "--quiet", "--depth", "1", "--", address];
        run(Command::new("git").args(clone).arg(dir), PATIENCE)
    };
    let mut stale = lock(&STALE);
    match &brought {
        Ok(()) => stale.remove(dir),
        Err(why) => stale.insert(dir.to_path_buf(), why.clone()),
    };
    brought
}

/// Delete the copy at `dir` — a folder under `copies`, and nothing that
/// lies anywhere else is ever deleted here. It is the app's own, and its
/// repository brings it back. A copy that is not there is deleted already.
/// The folders that led to it go too, as far as nothing else is in them: a
/// host's folder with no copy under it says nothing.
pub(crate) fn discard(copies: &Path, dir: &Path) -> Result<(), String> {
    if !dir
        .strip_prefix(copies)
        .is_ok_and(|under| !under.as_os_str().is_empty())
    {
        return Err(format!("{} is no copy of a repository", dir.display()));
    }
    let _working = lock(&WORKING);
    lock(&STALE).remove(dir);
    remove_dir_sparing(dir, None)?;
    let led = dir.ancestors().skip(1).take_while(|above| *above != copies);
    // One that still holds something stays, and so does all above it.
    for above in led {
        if std::fs::remove_dir(above).is_err() {
            break;
        }
    }
    Ok(())
}

/// Do `work` on a thread of its own: what waits for git — a run of it, or
/// the lock a run holds — holds up nobody who did not ask for it.
pub(crate) fn aside(work: impl FnOnce() + Send + 'static) -> Result<(), String> {
    std::thread::Builder::new()
        .name("prompt repositories".to_string())
        .spawn(work)
        .map(drop)
        .map_err(|error| error.to_string())
}

/// Bring the copy of every repository on the list up to date, and tell the
/// windows to list anew. A copy that could not be brought up to date stays
/// as it is, with a trace, and says so on its row. Nothing is run where no
/// repository is listed.
fn update_all(app: &tauri::AppHandle) {
    let mut any = false;
    for root in roots(app) {
        if let Some(address) = &root.git {
            any = true;
            bring(address, &root.path).or_log(&format!(
                "bring the copy at {} up to date",
                root.path.display()
            ));
        }
    }
    if any {
        library::changed(app);
    }
}

/// How often the copies are brought up to date while the app runs, after
/// the once at its start — as often as the app looks for its own update
/// (CHECK_INTERVAL_MS in src/lib/updater.ts; pinned by a ts_mirror test in
/// lib.rs).
pub(crate) const UPDATE_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// How often the clock is looked at for that. A thread that waits may count
/// none of the time the computer sleeps through — Linux and Windows say that
/// it does not — so the day is told by the clock rather than waited out, or
/// it would last for as long as the computer takes to be awake for one.
const LOOK_EVERY: Duration = Duration::from_secs(60 * 60);

/// Keep the copies up to date for as long as the app runs: now, and every
/// `UPDATE_EVERY` from then on, on a thread of its own — the network takes
/// its time.
pub(crate) fn keep_current(app: &tauri::AppHandle) {
    let app = app.clone();
    aside(move || {
        loop {
            update_all(&app);
            let updated = SystemTime::now();
            while updated.elapsed().is_ok_and(|since| since < UPDATE_EVERY) {
                std::thread::sleep(LOOK_EVERY);
            }
        }
    })
    .or_log("start keeping the repositories' copies up to date");
}

/// Bring the copy at `path` — a repository's, one on the list — up to date
/// now: the button on its row in the settings window. How it went is the
/// row's to say (`stale`), as it says how the daily update went, so a
/// failure of git's is no failure of this command. The work waits on the
/// network, where it holds up no other command (`off_runtime`).
#[tauri::command]
pub(crate) async fn update_prompt_repository(
    app: tauri::AppHandle,
    path: String,
) -> Result<(), String> {
    let update = move || {
        let roots = roots(&app);
        let copy = roots.iter().find(|root| root.path == Path::new(&path));
        let (address, dir) = copy
            .and_then(|root| Some((root.git.as_deref()?, &root.path)))
            .ok_or_else(|| format!("no repository's copy at {path:?}"))?;
        bring(address, dir).or_log("bring a repository's copy up to date");
        Ok(())
    };
    off_runtime(update).await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::FOLDER_FILE;

    /// A repository is called by its address's host and path, whichever way
    /// it is reached and whoever signs in, and its copy is kept by that name
    /// — nowhere but under the folder the copies are kept in.
    #[test]
    fn a_copy_is_kept_where_the_address_says() {
        let copies = Path::new("/data/repositories");
        for address in [
            "https://example.com/team/prompts.git",
            "https://example.com/team/prompts",
            "https://example.com/team/prompts/",
            "https://name@example.com/team/prompts.git",
            "https://name:secret@example.com/team/prompts.git",
            "ssh://git@example.com/team/prompts.git",
            "git@example.com:team/prompts.git",
            "example.com:team/prompts",
        ] {
            assert_eq!(
                name_of(address).as_deref(),
                Some("example.com/team/prompts"),
                "{address}"
            );
        }
        assert_eq!(
            copy_of(copies, "git@example.com:team/prompts.git"),
            Some(copies.join("example.com").join("team").join("prompts"))
        );
        assert_eq!(
            name_of("https://example.com:8443/a@b/c.git").as_deref(),
            Some("example.com/8443/a@b/c")
        );
        assert_eq!(
            name_of("https://example.com/../../x/./y?z.git").as_deref(),
            Some("example.com/x/y-z")
        );
        for path in [
            r"C:\work\prompts",
            "C:/work/prompts",
            r"C:\work\prompts.git\",
        ] {
            assert_eq!(name_of(path).as_deref(), Some("C/work/prompts"), "{path}");
        }
        for nothing in ["", "   ", "https://", "../..", "/", ":", r"\"] {
            assert_eq!(copy_of(copies, nothing), None, "{nothing:?}");
        }
    }

    /// What git said is cut down to why it failed.
    #[test]
    fn a_failure_is_git_s_own_reason() {
        let said = "\nremote: Repository not found.\nfatal: repository 'x' not found\n\nPlease make sure you have the correct access rights\nand the repository exists.\n";
        assert_eq!(
            reason(said),
            "remote: Repository not found. fatal: repository 'x' not found"
        );
        assert_eq!(reason(" \n"), "git failed, and did not say why");
    }

    /// Run git in the folder at `dir`, for a test's own repository: as
    /// somebody with a name, whatever this computer's git is set up to do.
    fn git(dir: &Path, args: &[&str]) {
        let whose = [
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
        ];
        let git = &mut Command::new("git");
        run(git.arg("-C").arg(dir).args(whose).args(args), PATIENCE)
            .unwrap_or_else(|why| panic!("git {args:?}: {why}"));
    }

    /// Commit `files` to the repository at `dir` — each a name and what it
    /// holds, nothing for a file to take away.
    fn commit(dir: &Path, files: &[(&str, Option<&str>)]) {
        for (name, content) in files {
            match content {
                Some(content) => std::fs::write(dir.join(name), content).expect("write"),
                None => std::fs::remove_file(dir.join(name)).expect("remove"),
            }
        }
        git(dir, &["add", "--all"]);
        git(dir, &["commit", "--quiet", "--message", "change"]);
    }

    /// A copy is made of a repository's newest state and brought up to date
    /// in place: what the repository gained is there, what it lost is gone,
    /// and a file of its that was changed in the copy is the repository's
    /// again. A copy that could not be brought up to date says why until it
    /// is; one that goes is deleted, and nothing is that is no copy.
    #[test]
    fn a_copy_follows_its_repository() {
        let dir = crate::config::scratch_dir("repositories-copy");
        let repository = dir.join("repository");
        std::fs::create_dir_all(&repository).expect("mkdir");
        git(&repository, &["init", "--quiet"]);
        commit(
            &repository,
            &[(FOLDER_FILE, Some("{}")), ("one.md", Some("first"))],
        );
        let address = repository.to_string_lossy();
        let copies = dir.join("copies");
        let copy = copy_of(&copies, "example.com:team/prompts").expect("a place for the copy");

        assert!(bring(&dir.join("nowhere").to_string_lossy(), &copy).is_err());
        assert!(!copy.exists(), "a copy that was not made leaves nothing");
        assert!(stale(&copy).is_some());

        bring(&address, &copy).expect("copied");
        assert_eq!(stale(&copy), None);
        let read = |name: &str| std::fs::read_to_string(copy.join(name)).ok();
        assert_eq!(read("one.md").as_deref(), Some("first"));

        commit(&repository, &[("one.md", None), ("two.md", Some("second"))]);
        std::fs::write(copy.join(FOLDER_FILE), "changed here").expect("write");
        bring(&address, &copy).expect("brought up to date");
        assert_eq!(read("one.md"), None);
        assert_eq!(read("two.md").as_deref(), Some("second"));
        assert_eq!(read(FOLDER_FILE).as_deref(), Some("{}"));

        std::fs::remove_dir_all(&repository).expect("the repository goes away");
        assert!(bring(&address, &copy).is_err());
        assert!(stale(&copy).is_some());
        assert_eq!(read("two.md").as_deref(), Some("second"), "the copy stays");

        assert!(discard(&copies, &dir).is_err());
        assert!(discard(&copies, &copies).is_err());
        assert!(dir.exists(), "what is no copy is not deleted");
        let beside = copy_of(&copies, "example.com:team/handbook").expect("a place beside it");
        std::fs::create_dir_all(&beside).expect("mkdir");
        discard(&copies, &copy).expect("deleted");
        assert!(!copy.exists());
        assert_eq!(stale(&copy), None);
        assert!(beside.is_dir(), "what is beside a copy stays");
        discard(&copies, &copy).expect("deleted already");
        discard(&copies, &beside).expect("deleted");
        assert!(
            copies.is_dir() && !copies.join("example.com").exists(),
            "the folders that led to a copy go with the last one in them"
        );

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A run of git that does not end is stopped when the time is up, and
    /// so is what git started: the program that talks to the server lets go
    /// of it. The server here takes the connection and never says a word.
    #[test]
    fn a_run_that_does_not_end_is_stopped_with_what_it_started() {
        use std::io::Read;
        use std::sync::mpsc;

        let dir = crate::config::scratch_dir("repositories-stopped");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let (gone, let_go) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut asking, _) = listener.accept().expect("a connection");
            let mut asked = [0; 1024];
            while asking.read(&mut asked).is_ok_and(|read| read > 0) {}
            // Nobody listens any more once the test has given up waiting.
            gone.send(()).ok();
        });

        let address = format!("http://127.0.0.1:{port}/prompts.git");
        // No proxy between git and the server, whatever this computer's git
        // is set up with.
        let clone = ["-c", "http.proxy=", "clone", "--quiet", "--", &address];
        let git = &mut Command::new("git");
        let stopped = run(
            git.args(clone).arg(dir.join("copy")),
            Duration::from_secs(5),
        );
        assert!(
            stopped
                .as_ref()
                .is_err_and(|why| why.contains("was stopped")),
            "{stopped:?}"
        );
        let_go
            .recv_timeout(Duration::from_secs(20))
            .expect("what git started is stopped with it, and lets go of the server");

        if dir.exists() {
            std::fs::remove_dir_all(&dir).expect("cleanup");
        }
    }
}
