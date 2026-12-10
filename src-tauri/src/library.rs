//! The library: what the prompt folders hold, as it was last read.
//!
//! A copy cannot wait for a folder. One on a drive that does not answer, or
//! with files a sync client fetches only when they are read, takes seconds
//! to read, or minutes — and the popup is to be there at once. So no copy
//! reads a folder. The folders are read on threads of their own, what was
//! read is kept here, and a copy takes what is known after waiting a moment
//! for what has changed:
//!
//! - Every copy, and every list a window asks for, has each folder looked at
//!   (`Library::look_at`) — your own, and each one you added, with the
//!   prompt folders inside it. A look walks the folder for its files and
//!   their stamps — size and time of the last write, for which no file is
//!   read — and reads only a file that is new or whose stamp has changed
//!   (or whose stamp cannot tell: see `SETTLED`).
//! - Whoever asked waits `PATIENCE` for those looks. An edit to a file on a
//!   disk that answers is read long before that, so it counts at the very
//!   next copy. A look that takes longer goes on by itself: what was read of
//!   a file before stands until the file has been read again, a file never
//!   read is not there yet, and when the look ends with something new the
//!   windows are told to list anew (`PROMPTS_CHANGED`).
//! - A folder has one look at a time, and each folder its own: one that
//!   stalls holds up no other, and stalled looks do not pile up.
//! - What is kept has a size (`ROOM`), for the app stays resident: a folder
//!   of thousands of documents, added by mistake, is not taken in whole.
//!
//! Nothing here asks what keeps a folder current, or what kind of file one
//! is: slow is found out by waiting, so it is the same code for a sync
//! client's folder, a network drive, and a disk that is merely busy.

use crate::folders::{
    COPY_IS_FIXED, Disk, Found, FoundFolder, OnDisk, Root, Stamp, Walk, folder_file, root_titles,
    roots, text_in, too_large, within,
};
use crate::prompts::{self, PromptFile};
use crate::rules::{self, Rule};
use crate::{OrLog, lock, warn_once};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use tauri::Emitter;

/// How long a copy, or a window asking for its lists, waits for the looks at
/// the folders. Listing a folder on a disk that answers and reading the file
/// that changed takes a few milliseconds, so this is only ever waited out
/// for a folder that is slow — and then it is the whole of what the folders
/// add to the time between the keys and the popup.
const PATIENCE: Duration = Duration::from_millis(200);

/// The most bytes kept of all the folders together — prompts are a few KB
/// each, so this is room for hundreds of them and nothing to a resident
/// app's memory. Folders are served in their order of precedence: yours
/// first, then the added ones as they are listed.
const ROOM: usize = 1024 * 1024;

/// What a file costs to keep besides its text: its paths, its stamp, the
/// rest of its entry — roughly.
const ENTRY_BYTES: usize = 256;

/// How long a file must have stood unwritten, when it was read, for its
/// stamp to be taken at its word from then on. A file written twice within
/// what its disk's clock can tell apart, to the same size, has one stamp for
/// two contents — two seconds is the coarsest such clock in use (FAT's) —
/// so a file read that soon after its last write is read once more at the
/// next look.
const SETTLED: Duration = Duration::from_secs(2);

/// The event every window hears when the folders hold something the windows
/// were not told of (`changed`; mirrored in src/lib/prompts.ts and pinned by
/// a ts_mirror test in lib.rs).
pub(crate) const PROMPTS_CHANGED: &str = "prompts-changed";

/// Tell the windows to list anew: the folders hold something they were not
/// told of — a look that somebody did not wait out ended with something new,
/// or a repository's copy was brought up to date.
pub(crate) fn changed(handle: &tauri::AppHandle) {
    handle
        .emit(PROMPTS_CHANGED, ())
        .or_log("emit prompts-changed");
}

/// What a look calls when it ends with something new after somebody went on
/// without it.
type Late = Arc<dyn Fn() + Send + Sync>;

/// A file's length, as a count of bytes to keep: what its text takes.
fn bytes(stamp: Stamp) -> usize {
    usize::try_from(stamp.len).unwrap_or(usize::MAX)
}

/// What was found out of one file, the last time it was read: what it holds
/// — nothing, for a file that turned out to be neither a prompt nor rules —
/// or why it holds nothing it set out to.
struct Leaf<T> {
    /// The file's stamp as it was listed for that read.
    stamp: Stamp,
    /// When the read began.
    read: SystemTime,
    held: Result<Option<T>, String>,
    /// The disk did not give the file that time: it is read again at the
    /// next look, whatever its stamp.
    unread: bool,
}

impl<T: PartialEq> Leaf<T> {
    /// Whether the file, listed with `stamp` now, is the one that was read:
    /// the stamp is the same, and the read came late enough after the last
    /// write for a stamp to tell (`SETTLED`).
    fn stands(&self, stamp: Stamp) -> bool {
        !self.unread
            && self.stamp == stamp
            && stamp.modified.is_some_and(|written| {
                self.read
                    .duration_since(written)
                    .is_ok_and(|rested| rested >= SETTLED)
            })
    }

    /// The bytes kept of the file's text: what is held of a file is about
    /// what the file has.
    fn bytes(&self) -> usize {
        match &self.held {
            Ok(Some(_)) => bytes(self.stamp),
            Ok(None) => 0,
            Err(reason) => reason.len(),
        }
    }

    /// Find a file listed with `stamp` its place in what is left of the
    /// `room`, given what is known of it: whether it is to be read — it is
    /// new, or no longer the file that was read — or `None` where there is
    /// no room for it, and what was known of it is dropped. A file `refused`
    /// for what its name or its size says of it is kept as that, and never
    /// read to find out more: a read fetches a file that a sync client keeps
    /// online.
    fn admit(
        known: &mut Option<Self>,
        stamp: Stamp,
        refused: Option<String>,
        room: &mut usize,
        changed: &mut bool,
    ) -> Option<bool> {
        let read = refused.is_none() && !known.as_ref().is_some_and(|known| known.stands(stamp));
        let text = match (&refused, &known) {
            (Some(reason), _) => reason.len(),
            (None, Some(known)) if !read => known.bytes(),
            (None, _) => bytes(stamp),
        };
        let Some(rest) = room.checked_sub(ENTRY_BYTES.saturating_add(text)) else {
            *changed |= known.take().is_some();
            return None;
        };
        *room = rest;
        if let Some(reason) = refused {
            let held = Err(reason);
            *changed |= known.as_ref().is_none_or(|known| known.held != held);
            *known = Some(Self {
                stamp,
                read: SystemTime::now(),
                held,
                unread: false,
            });
        }
        Some(read)
    }

    /// Take in a read of `file`, listed with `stamp` and begun at `read`:
    /// what the file holds, or the disk's refusal to give it. A file the
    /// disk does not give keeps what was read of it before — a prompt that
    /// worked goes on working while its file is out of reach, and is gone
    /// only with the file. Whether what is known of the file changed.
    fn settle(
        known: &mut Option<Self>,
        stamp: Stamp,
        read: SystemTime,
        held: std::io::Result<Result<Option<T>, String>>,
        file: &Path,
    ) -> bool {
        let (held, unread, changed) = match (held, known.take()) {
            (Ok(held), known) => {
                let changed = known.is_none_or(|known| known.held != held);
                (held, false, changed)
            }
            (Err(error), Some(Leaf { held: Ok(held), .. })) => {
                warn_once(format!(
                    "{}: cannot be read ({error}), what was read of it before stands",
                    file.display()
                ));
                (Ok(held), true, false)
            }
            (Err(error), known) => {
                let held = Err(format!("cannot be read ({error})"));
                let changed = known.is_none_or(|known| known.held != held);
                (held, true, changed)
            }
        };
        *known = Some(Self {
            stamp,
            read,
            held,
            unread,
        });
        changed
    }
}

/// A prompt file as a look listed it, with what is known of it: nothing
/// until it has been read once.
struct Slot {
    found: Found,
    leaf: Option<Leaf<PromptFile>>,
}

/// A prompt folder as it is kept.
struct KeptFolder {
    /// Where it is under the folder it was found in: empty for that folder
    /// itself.
    path: String,
    dir: PathBuf,
    /// The rules of its `zencopy.json`: nothing until it has been read
    /// once, which the look that found the folder is about to do — a folder
    /// there is no room for the rules of is not kept (`Kept::turn_to`).
    rules: Option<Leaf<Vec<Rule>>>,
    /// Its prompt files, in the walk's order.
    slots: Vec<Slot>,
}

/// What is left for a look to read once it has listed its folder: the
/// `zencopy.json` of a prompt folder, by the folder's place among the ones
/// kept, and the prompt files, each by its folder's place and its own among
/// that folder's slots — with where the file is and the stamp it was listed
/// with.
#[derive(Default)]
struct Due {
    rules: Vec<(usize, PathBuf, Stamp)>,
    files: Vec<(usize, usize, PathBuf, Stamp)>,
}

/// Whether a folder was there to be walked, the last time a look tried.
#[derive(Clone, Copy, Default, PartialEq)]
enum Listed {
    /// No look has come that far yet.
    #[default]
    NotYet,
    /// It could not be listed: its drive is away, or it was moved.
    Away,
    /// It is there, and no prompt folder: it has no `zencopy.json`.
    Plain,
    Yes,
}

/// A folder prompt folders are looked for in, as it is kept: the prompt
/// folders found in it, itself first. What was read of a folder that is not
/// there right now stays kept, unseen (`Shelf::read`): when the folder is
/// back with its files as they were, none of them is read again.
#[derive(Default)]
struct Kept {
    listed: Listed,
    folders: Vec<KeptFolder>,
}

impl Kept {
    /// The bytes this folder takes of the library's room.
    fn weight(&self) -> usize {
        let texts = self.folders.iter().flat_map(|folder| {
            let rules = folder.rules.as_ref().map(Leaf::bytes);
            let files = folder.slots.iter().map(|slot| match &slot.leaf {
                Some(leaf) => leaf.bytes(),
                None => bytes(slot.found.stamp),
            });
            files.chain(rules)
        });
        texts.fold(0, |sum, text| {
            sum.saturating_add(ENTRY_BYTES).saturating_add(text)
        })
    }

    /// Become the folder as a look just walked it — its prompt folders, each
    /// with its `zencopy.json` and its prompt files: what is known of a file
    /// that stands is kept, what is gone is dropped, and no more is taken in
    /// than `room` bytes — a prompt folder with its rules, or not at all, so
    /// that rules not read yet are rules about to be read
    /// (`FolderRead::rules_unread`). A file that its name or its size says
    /// is not what it set out to be is kept as that, with the reason, and is
    /// not among what is left to read (`Leaf::admit`). Returns whether
    /// anything is other than it was already, and what is left to read — the
    /// folders' own files first, then prompt files never read, then the ones
    /// to read again, then the ones the disk did not give last time, which
    /// may well hold the look up again.
    fn turn_to(&mut self, root: &Root, found: Vec<FoundFolder>, mut room: usize) -> (bool, Due) {
        let mut changed = self.listed != Listed::Yes;
        self.listed = Listed::Yes;
        let was: Vec<String> = self.folders.iter().map(|kept| kept.path.clone()).collect();
        // What is known goes by where each file is: a file that comes to
        // lie in another prompt folder — one was made around it — is still
        // the file that was read.
        let mut known_rules = HashMap::new();
        let mut known_files = HashMap::new();
        for kept in self.folders.drain(..) {
            if let Some(leaf) = kept.rules {
                known_rules.insert(folder_file(&kept.dir), leaf);
            }
            for slot in kept.slots {
                if let Some(leaf) = slot.leaf {
                    known_files.insert(slot.found.file, leaf);
                }
            }
        }
        let mut due = Due::default();
        let (mut again, mut unread) = (Vec::new(), Vec::new());
        // One prompt folder after the other, until there is no room for the
        // next file: `None` from there on.
        let fits = found.into_iter().try_for_each(|found| {
            let at = self.folders.len();
            let rules_file = folder_file(&found.dir);
            let mut rules = known_rules.remove(&rules_file);
            let (stamp, refused) = (found.rules, too_large(found.rules.len));
            if Leaf::admit(&mut rules, stamp, refused, &mut room, &mut changed)? {
                due.rules.push((at, rules_file, stamp));
            }
            self.folders.push(KeptFolder {
                path: found.path,
                dir: found.dir,
                rules,
                slots: Vec::new(),
            });
            let kept = &mut self.folders[at];
            for file in found.files {
                let mut leaf = known_files.remove(&file.file);
                let refused = prompts::reserved(&file.path).or_else(|| too_large(file.stamp.len));
                if Leaf::admit(&mut leaf, file.stamp, refused, &mut room, &mut changed)? {
                    let place = (at, kept.slots.len(), file.file.clone(), file.stamp);
                    match &leaf {
                        None => due.files.push(place),
                        Some(leaf) if leaf.unread => unread.push(place),
                        Some(_) => again.push(place),
                    }
                }
                kept.slots.push(Slot { found: file, leaf });
            }
            Some(())
        });
        // What is left of what was known is of files that are gone, that
        // are no prompts any more, or that there is no room for.
        changed |= !known_rules.is_empty() || !known_files.is_empty();
        changed |= !self.folders.iter().map(|kept| &kept.path).eq(&was);
        due.files.extend(again);
        due.files.extend(unread);
        if fits.is_none() {
            warn_once(format!(
                "prompt folder {}: the folders hold more than the {} KB of prompts and rules the app keeps, the rest is not read",
                root.path.display(),
                ROOM / 1024
            ));
        }
        (changed, due)
    }
}

/// How far the app has come with a folder — what the settings window says of
/// one that lists no prompts.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Seen {
    /// It has not been read through yet: nothing can be said of it.
    Reading,
    /// It is not there to be listed: its drive is away, or it was moved.
    Away,
    /// It is there, and no prompt folder: it has no `zencopy.json`.
    Plain,
    /// It is there, and the disk did not give all of its files.
    Unread,
    /// It has been read, and holds what it holds.
    Ready,
}

/// A prompt file as it was last read: the path its prompt folder knows its
/// prompt by, where the file is, and what it holds — a prompt, nothing (a
/// README), or why it holds none — and whether the disk did not give it that
/// time, which says nothing of the file itself.
pub(crate) struct FileRead {
    pub(crate) path: String,
    pub(crate) file: PathBuf,
    pub(crate) held: Result<Option<PromptFile>, String>,
    pub(crate) unread: bool,
}

/// A prompt folder as it was last read: where it is under the folder it was
/// found in (empty for that folder itself) and on the disk, its prompt files
/// in the walk's order, and the rules its `zencopy.json` holds — none for an
/// empty one, or one not read yet — or why it holds none it set out to.
pub(crate) struct FolderRead {
    pub(crate) path: String,
    pub(crate) dir: PathBuf,
    pub(crate) files: Vec<FileRead>,
    pub(crate) rules: Result<Vec<Rule>, String>,
    /// Whether nothing is known of the rules: a look is yet to read the
    /// `zencopy.json`, or the disk did not give it and nothing was read of
    /// it before. A copy that comes to such a folder runs nothing
    /// (`rules::resolve_prompt`): one of the rules might have been its.
    pub(crate) rules_unread: bool,
}

/// A folder prompt folders are looked for in, as it was last read: what it
/// is called on screen (`folders::titles`; your own is called nothing), how
/// far the reading has come, and the prompt folders found in it, itself
/// first — none for a folder that is not there right now, or is no prompt
/// folder.
pub(crate) struct RootRead {
    pub(crate) root: Root,
    pub(crate) title: String,
    pub(crate) state: Seen,
    pub(crate) folders: Vec<FolderRead>,
}

impl RootRead {
    /// Whether nothing is known of what this folder holds: it has not been
    /// listed yet, or is not there to be — so nothing of the rules of the
    /// prompt folders in it either, however many there are
    /// (`FolderRead::rules_unread` says so of one that is listed).
    pub(crate) fn unread(&self) -> bool {
        self.folders.is_empty() && matches!(self.state, Seen::Reading | Seen::Away)
    }

    /// What the app knows the prompt by that `folder`, one of this folder's
    /// prompt folders, knows as `path` (`Root::id_of`). A prompt gets its id
    /// here and a rule asks for one here: the two meet only as long as both
    /// are made the one way.
    pub(crate) fn id_of(&self, folder: &FolderRead, path: &str) -> String {
        self.root.id_of(&within(&folder.path, path))
    }

    /// What the prompts of `folder`, one of this folder's prompt folders,
    /// are listed under on screen: this folder's name, with where `folder`
    /// is under it — or nothing, for your own folder itself, which has no
    /// name to say.
    pub(crate) fn listed(&self, folder: &FolderRead) -> Option<String> {
        Some(within(&self.title, &folder.path)).filter(|name| !name.is_empty())
    }
}

/// Every prompt folder of `roots`, in the order their rules are looked at,
/// each with the folder it was found in.
pub(crate) fn prompt_folders(roots: &[RootRead]) -> impl Iterator<Item = (&RootRead, &FolderRead)> {
    roots
        .iter()
        .flat_map(|read| read.folders.iter().map(move |folder| (read, folder)))
}

/// The prompt folder at `dir` among those of `roots`, to write in. The
/// windows say which folder a file is to be written in, and nothing is
/// written on their word where no prompt folder was read — nor in a
/// repository's copy, which is the repository's (`COPY_IS_FIXED`).
pub(crate) fn prompt_folder<'a>(
    roots: &'a [RootRead],
    dir: &Path,
) -> Result<(&'a RootRead, &'a FolderRead), String> {
    let (read, folder) = prompt_folders(roots)
        .find(|(_, folder)| folder.dir == dir)
        .ok_or_else(|| format!("no prompt folder at {}", dir.display()))?;
    match read.root.git {
        Some(_) => Err(COPY_IS_FIXED.to_string()),
        None => Ok((read, folder)),
    }
}

/// A folder's place in the library: what is kept of it, and the look at it.
struct Shelf {
    root: Root,
    inner: Mutex<Inner>,
    /// Signalled when a look ends.
    turned: Condvar,
}

#[derive(Default)]
struct Inner {
    kept: Kept,
    /// How many looks have ended: what tells whoever waits that the look it
    /// waited for is over, even if the next has begun.
    looks: u64,
    /// When the look in flight began.
    looking: Option<Instant>,
    /// Whether somebody went on without the look in flight.
    left: bool,
    /// The folder is off the list: a look still at it reads no further.
    gone: bool,
}

impl Shelf {
    fn new(root: Root) -> Self {
        Self {
            root,
            inner: Mutex::default(),
            turned: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        lock(&self.inner)
    }

    /// Look at the folder: walk it, read what is new or has changed — each
    /// file kept as soon as it is read, so that whoever asks meanwhile gets
    /// the folder as far as it has been read — and say whether anything is
    /// other than it was. The lock is never held across a call to the disk.
    fn look(&self, disk: &dyn Disk, room: usize) -> bool {
        let found = match self.root.walk(disk) {
            Walk::Folders(found) => found,
            Walk::Away => return self.is_now(Listed::Away),
            Walk::Plain => return self.is_now(Listed::Plain),
        };
        let (mut changed, due) = self.lock().kept.turn_to(&self.root, found, room);
        // Only a look changes what is kept, and a folder has one at a time:
        // every place below is still the file's.
        for (at, file, stamp) in due.rules {
            let read = SystemTime::now();
            let held = disk
                .read(&file)
                .map(|bytes| text_in(bytes).and_then(|text| rules::rules_in(&text, &file)));
            let known = &mut self.lock().kept.folders[at].rules;
            changed |= Leaf::settle(known, stamp, read, held, &file);
        }
        for (at, slot, file, stamp) in due.files {
            if self.lock().gone {
                break;
            }
            let read = SystemTime::now();
            let held = disk
                .read(&file)
                .map(|bytes| text_in(bytes).and_then(|text| prompts::prompt_in(&text)));
            let known = &mut self.lock().kept.folders[at].slots[slot].leaf;
            changed |= Leaf::settle(known, stamp, read, held, &file);
        }
        changed
    }

    /// Note that the folder could not be walked, and why; whether that is
    /// news. What was read of it stays kept (see `Kept`).
    fn is_now(&self, listed: Listed) -> bool {
        std::mem::replace(&mut self.lock().kept.listed, listed) != listed
    }

    /// One look from beginning to end, on a thread of its own: `late` is
    /// called if it ends with something new after somebody went on without
    /// it — unless the folder is off the list by then, and nobody's any
    /// more.
    fn look_through(&self, disk: &dyn Disk, room: usize, late: &Late) {
        let changed = self.look(disk, room);
        let tell = {
            let mut inner = self.lock();
            inner.looking = None;
            inner.looks += 1;
            changed && inner.left && !inner.gone
        };
        self.turned.notify_all();
        if tell {
            late();
        }
    }

    /// The folder as it is kept right now.
    fn read(&self, inner: &Inner) -> RootRead {
        let kept = &inner.kept;
        let leaves = || {
            let slots = kept.folders.iter().flat_map(|folder| &folder.slots);
            slots.map(|slot| slot.leaf.as_ref())
        };
        let state = match kept.listed {
            Listed::NotYet => Seen::Reading,
            Listed::Away => Seen::Away,
            Listed::Plain => Seen::Plain,
            Listed::Yes if leaves().any(|leaf| leaf.is_none()) => Seen::Reading,
            Listed::Yes if leaves().flatten().any(|leaf| leaf.unread) => Seen::Unread,
            Listed::Yes => Seen::Ready,
        };
        // A shared prompt comes and goes with its folder: of one that is
        // not there right now, nothing of what is kept is shown.
        let there = kept.listed == Listed::Yes;
        let folders = kept.folders.iter().filter(|_| there).map(|folder| {
            let files = folder.slots.iter().filter_map(|slot| {
                let leaf = slot.leaf.as_ref()?;
                Some(FileRead {
                    path: slot.found.path.clone(),
                    file: slot.found.file.clone(),
                    held: leaf.held.clone(),
                    unread: leaf.unread,
                })
            });
            let rules = folder.rules.as_ref();
            FolderRead {
                path: folder.path.clone(),
                dir: folder.dir.clone(),
                files: files.collect(),
                rules: rules.map_or(Ok(Vec::new()), |leaf| {
                    leaf.held.clone().map(Option::unwrap_or_default)
                }),
                // A file the disk did not give keeps what was read of it
                // before (`Leaf::settle`): unread and holding nothing, it
                // was never read.
                rules_unread: rules.is_none_or(|leaf| leaf.unread && leaf.held.is_err()),
            }
        });
        RootRead {
            root: self.root.clone(),
            // What it is called depends on the other folders: whoever reads
            // them all says (`Library::current`).
            title: String::new(),
            state,
            folders: folders.collect(),
        }
    }
}

/// What the folders hold, kept between copies, and the looks that keep it
/// current.
pub(crate) struct Library {
    disk: Arc<dyn Disk>,
    /// The most bytes kept of all the folders together.
    room: usize,
    /// How the windows are told that the folders hold something new.
    late: Late,
    /// The folders being read, in their order of precedence.
    shelves: Mutex<Vec<Arc<Shelf>>>,
}

impl Library {
    fn new(disk: Arc<dyn Disk>, room: usize, late: Late) -> Self {
        Self {
            disk,
            room,
            late,
            shelves: Mutex::default(),
        }
    }

    /// Have each of `roots` looked at — a folder that has a look in flight
    /// keeps that one — and forget the folders that are no longer among
    /// them. A folder's room is what the folders before it leave, as they
    /// are kept when its look begins: where they have grown since — and at
    /// the first looks, when nothing is kept of any folder yet — its next
    /// look gives the room back.
    fn look_at(&self, roots: &[Root]) -> Vec<Arc<Shelf>> {
        let shelves = {
            let mut shelves = lock(&self.shelves);
            let now: Vec<Arc<Shelf>> = roots
                .iter()
                .map(
                    |root| match shelves.iter().find(|shelf| shelf.root == *root) {
                        Some(shelf) => Arc::clone(shelf),
                        None => Arc::new(Shelf::new(root.clone())),
                    },
                )
                .collect();
            for shelf in shelves.iter() {
                if !now.iter().any(|kept| Arc::ptr_eq(kept, shelf)) {
                    shelf.lock().gone = true;
                }
            }
            shelves.clone_from(&now);
            now
        };
        let mut room = self.room;
        for shelf in &shelves {
            let mut inner = shelf.lock();
            if inner.looking.is_none() {
                let (shelf, disk, late) = (
                    Arc::clone(shelf),
                    Arc::clone(&self.disk),
                    Arc::clone(&self.late),
                );
                let look = move || shelf.look_through(&*disk, room, &late);
                match std::thread::Builder::new()
                    .name("prompt folder".to_string())
                    .spawn(look)
                {
                    Ok(_) => {
                        inner.looking = Some(Instant::now());
                        inner.left = false;
                    }
                    Err(error) => warn_once(format!(
                        "prompt folders: no thread to read them on ({error}), what was read before stands"
                    )),
                }
            }
            room = room.saturating_sub(inner.kept.weight());
        }
        shelves
    }

    /// What `roots` hold, as far as it is known after `patience`: every
    /// folder is looked at, and each look is waited for until it ends or has
    /// run that long, whichever comes first — a look that was running
    /// already when this was asked has had part of its time. A look that is
    /// not waited out goes on, and tells the windows if it ends with
    /// something new.
    fn current(&self, roots: &[Root], patience: Duration) -> Vec<RootRead> {
        let asked = Instant::now();
        let mut read: Vec<RootRead> = self
            .look_at(roots)
            .iter()
            .map(|shelf| {
                let mut inner = shelf.lock();
                if let Some(began) = inner.looking {
                    let looks = inner.looks;
                    let rest =
                        (began.min(asked) + patience).saturating_duration_since(Instant::now());
                    let (waited, time) = shelf
                        .turned
                        .wait_timeout_while(inner, rest, |inner| {
                            inner.looking.is_some() && inner.looks == looks
                        })
                        .unwrap_or_else(PoisonError::into_inner);
                    inner = waited;
                    inner.left |= time.timed_out();
                }
                shelf.read(&inner)
            })
            .collect();
        for (read, title) in read.iter_mut().zip(root_titles(roots)) {
            read.title = title;
        }
        read
    }
}

/// The app's library, of the folders on its disk; it tells the windows
/// through `handle`.
fn library(handle: &tauri::AppHandle) -> &'static Library {
    static LIBRARY: OnceLock<Library> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        let handle = handle.clone();
        Library::new(Arc::new(OnDisk), ROOM, Arc::new(move || changed(&handle)))
    })
}

/// What the prompt folders hold — yours, then the ones in the folders you
/// added — as far as it is known a moment from now (`PATIENCE`): what a copy
/// runs on, and what the windows list.
pub(crate) fn current(handle: &tauri::AppHandle) -> Vec<RootRead> {
    library(handle).current(&roots(handle), PATIENCE)
}

/// Begin reading the folders, for nobody yet: at startup, so that what a
/// folder is slow to give is there by the first copy.
pub(crate) fn warm(handle: &tauri::AppHandle) {
    library(handle).look_at(&roots(handle));
}

/// What `roots` hold on the disk, read through: for a test of what is made
/// of a reading, which has no use for the keeping.
#[cfg(test)]
pub(crate) fn read_through(roots: &[Root]) -> Vec<RootRead> {
    Library::new(Arc::new(OnDisk), ROOM, Arc::new(|| {})).current(roots, Duration::from_secs(60))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::fixtures::{write_folder, write_prompt};
    use crate::folders::{Entry, FOLDER_FILE};
    use std::collections::HashSet;
    use std::sync::mpsc;

    /// The disk itself, staged for a test: it notes which files were read,
    /// holds a file or a folder back until it is let go, and refuses a file
    /// that is out of reach.
    #[derive(Default)]
    struct Staged {
        read: Mutex<Vec<PathBuf>>,
        held: Mutex<HashSet<PathBuf>>,
        let_go: Condvar,
        out_of_reach: Mutex<HashSet<PathBuf>>,
    }

    impl Staged {
        fn hold(&self, path: &Path) {
            lock(&self.held).insert(path.to_path_buf());
        }

        fn let_go(&self, path: &Path) {
            lock(&self.held).remove(path);
            self.let_go.notify_all();
        }

        fn wait(&self, path: &Path) {
            let mut held = lock(&self.held);
            while held.contains(path) {
                held = self
                    .let_go
                    .wait(held)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }

        fn lose(&self, path: &Path) {
            lock(&self.out_of_reach).insert(path.to_path_buf());
        }

        fn find(&self, path: &Path) {
            lock(&self.out_of_reach).remove(path);
        }

        /// The files read since this was last asked, by name.
        fn reads(&self) -> Vec<String> {
            std::mem::take(&mut *lock(&self.read))
                .iter()
                .map(|file| {
                    file.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect()
        }
    }

    impl Disk for Staged {
        fn list(&self, dir: &Path, most: usize) -> std::io::Result<Vec<(String, Entry)>> {
            self.wait(dir);
            OnDisk.list(dir, most)
        }

        fn read(&self, file: &Path) -> std::io::Result<Vec<u8>> {
            lock(&self.read).push(file.to_path_buf());
            self.wait(file);
            if lock(&self.out_of_reach).contains(file) {
                return Err(std::io::Error::other("out of reach"));
            }
            OnDisk.read(file)
        }
    }

    /// A library on a staged disk, with room for `room` bytes, and where the
    /// test hears what the library tells the windows.
    fn staged(room: usize) -> (Library, Arc<Staged>, mpsc::Receiver<()>) {
        let disk = Arc::new(Staged::default());
        let (tell, told) = mpsc::channel();
        let late = move || tell.send(()).expect("the test is listening");
        let library = Library::new(Arc::clone(&disk) as Arc<dyn Disk>, room, Arc::new(late));
        (library, disk, told)
    }

    /// Long enough for any look on a disk that answers; a test that waits
    /// this long has failed.
    const WAITED_OUT: Duration = Duration::from_secs(30);
    /// Long enough for a look on a disk that answers, on the slowest of
    /// machines, and never enough for a file that is held back.
    const A_MOMENT: Duration = Duration::from_secs(1);

    /// So many minutes ago: for a file, long enough since its last write
    /// for its stamp to be taken at its word.
    fn ago(minutes: u64) -> SystemTime {
        SystemTime::now() - Duration::from_secs(60 * minutes)
    }

    /// Make `file` one last written at `written`.
    fn date(file: &Path, written: SystemTime) {
        std::fs::File::options()
            .write(true)
            .open(file)
            .and_then(|file| file.set_modified(written))
            .expect("set the time of the last write");
    }

    /// Write a prompt labelled `label` to `file`, as one last written at
    /// `written`.
    fn write(file: &Path, label: &str, written: SystemTime) {
        write_prompt(file, label);
        date(file, written);
    }

    /// Make `dir` a prompt folder with no rules, long since.
    fn folder(dir: &Path) {
        write_folder(dir, "[]");
        date(&dir.join(FOLDER_FILE), ago(60));
    }

    /// The labels of the prompts a reading holds, folder by folder.
    fn labels(read: &[RootRead]) -> Vec<String> {
        prompts::read_prompts(read)
            .into_iter()
            .skip(prompts::DEFAULT_PROMPTS.len())
            .map(|prompt| prompt.label)
            .collect()
    }

    /// A file is read when it is new and when its stamp has changed — its
    /// size, or the time of its last write — and at no other look; one that
    /// is gone is forgotten.
    #[test]
    fn only_what_has_changed_is_read_again() {
        let dir = crate::config::scratch_dir("library-stamps");
        folder(&dir);
        write(&dir.join("a.md"), "A", ago(60));
        write(&dir.join("sub/b.md"), "B", ago(60));
        let roots = [Root::yours(dir.clone())];
        let (library, disk, told) = staged(ROOM);
        let look = || library.current(&roots, WAITED_OUT);

        assert_eq!(labels(&look()), ["A", "B"]);
        assert_eq!(disk.reads(), [FOLDER_FILE, "a.md", "b.md"]);
        assert_eq!(labels(&look()), ["A", "B"]);
        assert!(disk.reads().is_empty(), "nothing has changed");

        write(&dir.join("a.md"), "A, longer", ago(60));
        assert_eq!(labels(&look()), ["A, longer", "B"]);
        assert_eq!(disk.reads(), ["a.md"], "the size has changed");

        write(&dir.join("a.md"), "A, shorter", ago(30));
        assert_eq!(labels(&look()), ["A, shorter", "B"]);
        assert_eq!(disk.reads(), ["a.md"], "the size has not, the time has");

        std::fs::remove_file(dir.join("sub/b.md")).expect("remove");
        assert_eq!(labels(&look()), ["A, shorter"]);
        assert!(disk.reads().is_empty());
        assert!(
            told.try_recv().is_err(),
            "every look was waited out: nobody is told"
        );

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A stamp is taken at its word only if the file had stood a while when
    /// it was read: one read right after its last write is read once more.
    #[test]
    fn a_file_just_written_is_read_once_more() {
        let dir = crate::config::scratch_dir("library-fresh");
        folder(&dir);
        let file = dir.join("a.md");
        // As a file written this instant, on whatever clock: one written
        // later than it was read.
        write(&file, "A", SystemTime::now() + Duration::from_secs(3600));
        let roots = [Root::yours(dir.clone())];
        let (library, disk, _told) = staged(ROOM);
        let read = || -> Vec<String> {
            library.current(&roots, WAITED_OUT);
            let reads = disk.reads();
            reads
                .into_iter()
                .filter(|name| name != FOLDER_FILE)
                .collect()
        };

        assert_eq!(read(), ["a.md"]);
        assert_eq!(read(), ["a.md"]);
        write(&file, "A", ago(60));
        assert_eq!(read(), ["a.md"], "the time has changed");
        assert!(read().is_empty(), "and now it has stood");

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A copy does not wait for a file that is slow to read. What was read
    /// of the file before stands meanwhile, an edit to a file that reads at
    /// once counts all the same, a file never read is not there yet — and
    /// when the slow read ends, the windows are told and the next copy has
    /// it.
    #[test]
    fn a_copy_goes_on_without_a_file_that_is_slow_to_read() {
        let dir = crate::config::scratch_dir("library-slow-file");
        let (mine, slow, new) = (
            dir.join("own/mine.md"),
            dir.join("team/slow.md"),
            dir.join("team/new.md"),
        );
        folder(&dir.join("own"));
        folder(&dir.join("team"));
        write(&mine, "Mine", ago(60));
        write(&slow, "Slow", ago(60));
        let roots = [Root::yours(dir.join("own")), Root::added(dir.join("team"))];
        let (library, disk, told) = staged(ROOM);
        assert_eq!(
            labels(&library.current(&roots, WAITED_OUT)),
            ["Mine", "Slow"]
        );

        write(&mine, "Mine, changed", ago(30));
        write(&slow, "Slow, changed", ago(30));
        write(&new, "New", ago(30));
        disk.hold(&slow);
        disk.hold(&new);
        let read = library.current(&roots, A_MOMENT);
        assert_eq!(labels(&read), ["Mine, changed", "Slow"]);
        assert_eq!(read[1].state, Seen::Reading, "a file is yet to be read");
        assert!(told.try_recv().is_err(), "nothing new yet");
        // A second copy meanwhile starts no second look at the folder, and
        // does not wait for the one in flight a second time.
        assert_eq!(
            labels(&library.current(&roots, A_MOMENT)),
            ["Mine, changed", "Slow"]
        );

        disk.let_go(&new);
        disk.let_go(&slow);
        told.recv_timeout(WAITED_OUT)
            .expect("the windows are told when the look ends with something new");
        let read = library.current(&roots, WAITED_OUT);
        assert_eq!(labels(&read), ["Mine, changed", "New", "Slow, changed"]);
        assert_eq!(read[1].state, Seen::Ready);
        let reads = disk.reads();
        assert_eq!(
            reads.iter().filter(|name| *name == "slow.md").count(),
            2,
            "once at first, once when it had changed — the copies in between read nothing: {reads:?}"
        );

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A folder that does not even list holds up no other folder, and
    /// nothing is said of it until it has been read through once.
    #[test]
    fn a_folder_that_does_not_answer_holds_up_no_other() {
        let dir = crate::config::scratch_dir("library-slow-folder");
        let team = dir.join("team");
        folder(&dir.join("own"));
        folder(&team);
        write(&dir.join("own/mine.md"), "Mine", ago(60));
        write(&team.join("theirs.md"), "Theirs", ago(60));
        let roots = [Root::yours(dir.join("own")), Root::added(team.clone())];
        let (library, disk, told) = staged(ROOM);

        disk.hold(&team);
        let read = library.current(&roots, A_MOMENT);
        assert_eq!(labels(&read), ["Mine"]);
        assert_eq!((read[0].state, read[1].state), (Seen::Ready, Seen::Reading));
        write(&dir.join("own/mine.md"), "Mine, changed", ago(30));
        assert_eq!(
            labels(&library.current(&roots, A_MOMENT)),
            ["Mine, changed"],
            "your own folder is read while the other is stuck"
        );

        disk.let_go(&team);
        told.recv_timeout(WAITED_OUT).expect("the windows are told");
        let read = library.current(&roots, WAITED_OUT);
        assert_eq!(labels(&read), ["Mine, changed", "Theirs"]);
        assert_eq!(read[1].state, Seen::Ready);

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A file the disk does not give is tried again at every look, since
    /// nothing about the file says when it will be given; what was read of
    /// it before stands until then, and the windows are told nothing for a
    /// look that found the same again.
    #[test]
    fn a_file_out_of_reach_is_tried_again() {
        let dir = crate::config::scratch_dir("library-unread");
        let team = dir.join("team");
        folder(&team);
        let file = team.join("a.md");
        write(&file, "A", ago(60));
        let roots = [Root::added(team)];
        let (library, disk, told) = staged(ROOM);
        let look = || library.current(&roots, WAITED_OUT);
        let reads = || -> Vec<String> {
            let reads = disk.reads();
            reads
                .into_iter()
                .filter(|name| name != FOLDER_FILE)
                .collect()
        };

        disk.lose(&file);
        for _ in 0..2 {
            let read = look();
            assert_eq!(
                read[0].folders[0].files[0].held,
                Err("cannot be read (out of reach)".to_string())
            );
            assert_eq!(read[0].state, Seen::Unread);
            assert_eq!(reads(), ["a.md"]);
        }
        disk.find(&file);
        let read = look();
        assert_eq!(labels(&read), ["A"]);
        assert_eq!(read[0].state, Seen::Ready);
        assert_eq!(reads(), ["a.md"]);

        write(&file, "A, changed", ago(30));
        disk.lose(&file);
        for _ in 0..2 {
            let read = look();
            assert_eq!(labels(&read), ["A"], "what was read before stands");
            assert_eq!(read[0].state, Seen::Unread);
            assert_eq!(reads(), ["a.md"]);
        }
        disk.find(&file);
        assert_eq!(labels(&look()), ["A, changed"]);
        assert!(told.try_recv().is_err());

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// What a file's name or size says of it is not found out by reading
    /// it — a read would fetch a file a sync client keeps online: such a
    /// file is kept as what it is, with the reason, for the settings window
    /// to say.
    #[test]
    fn a_file_refused_by_its_name_or_size_is_not_read() {
        let dir = crate::config::scratch_dir("library-refused");
        let large = usize::try_from(crate::folders::MAX_FILE_BYTES).expect("fits") + 1;
        folder(&dir);
        folder(&dir.join("heavy"));
        std::fs::write(dir.join("heavy").join(FOLDER_FILE), " ".repeat(large)).expect("write");
        write(&dir.join("zencopy-summarize.md"), "Impostor", ago(60));
        write(&dir.join("mine.md"), "Mine", ago(60));
        std::fs::write(dir.join("large.md"), "a".repeat(large)).expect("write");
        let roots = [Root::yours(dir.clone())];
        let (library, disk, _told) = staged(ROOM);

        let read = library.current(&roots, WAITED_OUT);
        assert_eq!(disk.reads(), [FOLDER_FILE, "mine.md"]);
        let folders = &read[0].folders;
        let held: Vec<(&str, bool)> = folders[0]
            .files
            .iter()
            .map(|file| (file.path.as_str(), file.held.is_err()))
            .collect();
        assert_eq!(
            held,
            [
                ("large", true),
                ("mine", false),
                ("zencopy-summarize", true)
            ]
        );
        assert_eq!(labels(&read), ["Mine"]);
        assert_eq!(folders[1].path, "heavy");
        assert!(
            folders[1].rules.is_err(),
            "a folder whose own file is too large is a prompt folder whose rules do not read"
        );
        assert_eq!(read[0].state, Seen::Ready);

        // And at the next look as well: what is kept of such a file is not
        // a reason to read it, nor news.
        let again = library.current(&roots, WAITED_OUT);
        assert!(disk.reads().is_empty());
        assert_eq!(again[0].folders[0].files.len(), 3);

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// No more is kept than there is room for, your own folder first; what
    /// does not fit is not read, and is when room has been made.
    #[test]
    fn no_more_is_kept_than_there_is_room_for() {
        let dir = crate::config::scratch_dir("library-room");
        folder(&dir.join("own"));
        folder(&dir.join("team"));
        write(&dir.join("own/mine.md"), "Mine", ago(60));
        write(&dir.join("team/a.md"), "A", ago(60));
        write(&dir.join("team/b.md"), "B", ago(60));
        let roots = [Root::yours(dir.join("own")), Root::added(dir.join("team"))];
        // Room for the two folders' own files and two prompt files, and not
        // for a third.
        let (library, disk, _told) = staged(4 * (ENTRY_BYTES + 64));
        let look = || library.current(&roots, WAITED_OUT);

        // The first looks begin with nothing kept, each as if it had the
        // room to itself; from the second on, your folder has its part.
        look();
        assert_eq!(labels(&look()), ["Mine", "A"]);
        disk.reads();
        assert_eq!(labels(&look()), ["Mine", "A"]);
        assert!(disk.reads().is_empty(), "what does not fit is not read");

        std::fs::remove_file(dir.join("own/mine.md")).expect("remove");
        look();
        assert_eq!(labels(&look()), ["A", "B"]);

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A folder that is not there holds nothing, and says so; so does one
    /// that is no prompt folder. One that goes away — its drive, say — shows
    /// nothing while it is away, and is not read again when it is back with
    /// its files as they were.
    #[test]
    fn a_folder_that_is_away_is_not_read_again_when_it_is_back() {
        let dir = crate::config::scratch_dir("library-away");
        let team = dir.join("team");
        folder(&team);
        folder(&team.join("sales"));
        write(&team.join("a.md"), "A", ago(60));
        write(&team.join("sales/b.md"), "B", ago(60));
        std::fs::create_dir_all(dir.join("plain")).expect("mkdir");
        let roots = [
            Root::yours(dir.join("missing")),
            Root::added(team.clone()),
            Root::added(dir.join("plain")),
        ];
        let (library, disk, _told) = staged(ROOM);
        let look = || library.current(&roots, WAITED_OUT);

        let read = look();
        assert_eq!(labels(&read), ["A", "B"]);
        assert_eq!(
            [read[0].state, read[1].state, read[2].state],
            [Seen::Away, Seen::Ready, Seen::Plain]
        );
        let paths: Vec<&str> = read[1]
            .folders
            .iter()
            .map(|folder| folder.path.as_str())
            .collect();
        assert_eq!(paths, ["", "sales"]);
        assert_eq!(disk.reads(), [FOLDER_FILE, FOLDER_FILE, "a.md", "b.md"]);

        std::fs::rename(&team, dir.join("unplugged")).expect("rename");
        let read = look();
        assert!(labels(&read).is_empty());
        assert_eq!(read[1].state, Seen::Away);
        assert!(read[1].folders.is_empty());

        std::fs::rename(dir.join("unplugged"), &team).expect("rename");
        let read = look();
        assert_eq!(labels(&read), ["A", "B"]);
        assert_eq!(read[1].state, Seen::Ready);
        assert!(disk.reads().is_empty(), "nothing has changed");

        // A prompt folder made around a file takes the file over, and the
        // file is still the one that was read.
        folder(&team.join("mail"));
        std::fs::rename(team.join("a.md"), team.join("mail/a.md")).expect("rename");
        let read = look();
        let paths: Vec<&str> = read[1]
            .folders
            .iter()
            .map(|folder| folder.path.as_str())
            .collect();
        assert_eq!(paths, ["", "mail", "sales"]);
        assert_eq!(labels(&read), ["A", "B"]);

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// Of a prompt folder's rules nothing is known until its `zencopy.json`
    /// has been read once — while a look is still at the file, and when the
    /// disk did not give it — and of a folder that has not been listed yet,
    /// or is not there, nothing at all: a copy stops at these
    /// (`rules::resolve_prompt`). Rules that have been read stand while
    /// their file is out of reach, and a folder that is no prompt folder has
    /// none to wait for.
    #[test]
    fn nothing_is_known_of_rules_until_their_file_has_been_read() {
        let dir = crate::config::scratch_dir("library-rules-unread");
        let (team, slow) = (dir.join("team"), dir.join("slow"));
        folder(&team);
        folder(&slow);
        std::fs::create_dir_all(dir.join("plain")).expect("mkdir");
        let file = team.join(FOLDER_FILE);
        let roots = [
            Root::added(team.clone()),
            Root::added(slow.clone()),
            Root::added(dir.join("missing")),
            Root::added(dir.join("plain")),
        ];
        let (library, disk, _told) = staged(ROOM);
        // Of each folder: whether nothing is known of it at all, and whether
        // nothing is known of the rules of the prompt folders listed in it.
        let unread = |read: &[RootRead]| -> Vec<(bool, Vec<bool>)> {
            let of = |read: &RootRead| {
                let rules = read.folders.iter().map(|folder| folder.rules_unread);
                (read.unread(), rules.collect())
            };
            read.iter().map(of).collect()
        };

        disk.hold(&file);
        disk.hold(&slow);
        assert_eq!(
            unread(&library.current(&roots, A_MOMENT)),
            [
                (false, vec![true]),
                (true, vec![]),
                (true, vec![]),
                (false, vec![])
            ],
            "a file still being read, a folder not listed yet, one that is not there, a plain one"
        );

        disk.lose(&file);
        disk.let_go(&file);
        disk.let_go(&slow);
        let read = library.current(&roots, WAITED_OUT);
        assert_eq!(
            unread(&read)[..2],
            [(false, vec![true]), (false, vec![false])],
            "a file the disk did not give, of which nothing was read before"
        );
        assert!(read[0].folders[0].rules.is_err());

        disk.find(&file);
        let read = library.current(&roots, WAITED_OUT);
        assert_eq!(unread(&read)[0], (false, vec![false]));
        assert_eq!(read[0].folders[0].rules, Ok(Vec::new()));

        write_folder(
            &team,
            r#"[{ "when": { "app_name": "Mail" }, "prompt": "reply.md" }]"#,
        );
        date(&file, ago(30));
        disk.lose(&file);
        let read = library.current(&roots, WAITED_OUT);
        assert_eq!(unread(&read)[0], (false, vec![false]));
        assert_eq!(
            read[0].folders[0].rules,
            Ok(Vec::new()),
            "what was read before stands"
        );

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A prompt folder is kept with its rules or not at all: one whose
    /// `zencopy.json` there is no room for is among what is not read, and
    /// not a folder whose rules are yet to be read — every copy would stop
    /// at that one, for good.
    #[test]
    fn a_folder_with_no_room_for_its_rules_is_not_kept() {
        let dir = crate::config::scratch_dir("library-room-rules");
        folder(&dir.join("own"));
        folder(&dir.join("team"));
        write(&dir.join("team/a.md"), "A", ago(60));
        let roots = [Root::yours(dir.join("own")), Root::added(dir.join("team"))];
        // Room for one folder's own file, and not for a second.
        let (library, _disk, _told) = staged(ENTRY_BYTES + 64);
        let look = || library.current(&roots, WAITED_OUT);

        // The first looks begin with nothing kept, each as if it had the
        // room to itself; from the second on, your folder has its part.
        assert_eq!(look()[1].folders.len(), 1, "kept, with the room to itself");
        let read = look();
        assert_eq!(read[0].folders.len(), 1);
        assert!(!read[0].folders[0].rules_unread);
        assert!(read[1].folders.is_empty(), "not kept");
        assert!(!read[1].unread(), "and nothing a copy waits for");
        assert_eq!(read[1].state, Seen::Ready);

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A folder taken off the list is forgotten: a look still at it reads
    /// no further and tells nobody, and the folder is read anew if it comes
    /// back.
    #[test]
    fn a_folder_off_the_list_is_forgotten() {
        let dir = crate::config::scratch_dir("library-forgotten");
        let team = dir.join("team");
        folder(&team);
        let (a, b) = (team.join("a.md"), team.join("b.md"));
        write(&a, "A", ago(60));
        write(&b, "B", ago(60));
        let roots = [Root::added(team)];
        let (library, disk, told) = staged(ROOM);

        disk.hold(&a);
        assert!(labels(&library.current(&roots, A_MOMENT)).is_empty());
        let shelf = library.look_at(&roots).remove(0);
        library.look_at(&[]);
        assert!(lock(&library.shelves).is_empty());
        disk.let_go(&a);
        let ended = shelf
            .turned
            .wait_timeout_while(shelf.lock(), WAITED_OUT, |inner| inner.looking.is_some())
            .unwrap_or_else(PoisonError::into_inner);
        assert!(!ended.1.timed_out(), "the look ends");
        drop(ended);
        assert_eq!(
            disk.reads(),
            [FOLDER_FILE, "a.md"],
            "b.md is not read any more"
        );
        assert!(told.try_recv().is_err(), "and nobody is told");

        assert_eq!(labels(&library.current(&roots, WAITED_OUT)), ["A", "B"]);
        assert_eq!(disk.reads(), [FOLDER_FILE, "a.md", "b.md"], "read anew");

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }
}
