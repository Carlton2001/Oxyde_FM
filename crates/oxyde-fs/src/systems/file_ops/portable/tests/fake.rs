//! A phone in memory, answering the thread that installed it.
use crate::models::FileEntry;
use crate::platform::{NewPortableFile, PortableSession};
use crate::utils::portable_path::{self, child, is_within, same_path, split};
use std::cell::RefCell;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub(crate) const STORAGE: &str = "mtp://Phone/Interne";

#[derive(Clone)]
struct Item {
    path: String,
    /// None for a folder.
    content: Option<Vec<u8>>,
    modified: u64,
}

struct State {
    items: Vec<Item>,
    /// Files it holds without listing them.
    unlisted: Vec<String>,
    /// Whether its user is still to allow it: its storage then looks empty.
    hides: bool,
    /// Whether it moves without transferring.
    relocates: bool,
    /// Says it moves, and moves nothing.
    pretends: bool,
    /// Files it does not manage to give, once begun, nor to delete.
    refused: Vec<String>,
    /// Set for a while once the next file it gives is begun.
    pauses: Option<Arc<AtomicBool>>,
    /// What happens once it has given so many more files.
    after_reads: Option<(usize, Box<dyn FnOnce() + Send>)>,
    /// Requests it refuses, each once.
    fails: Vec<&'static str>,
    /// Changes the next file it takes.
    corrupts: bool,
    /// Requests it still answers.
    answers: usize,
    free: u64,
    requests: Vec<&'static str>,
}

#[derive(Clone)]
pub(crate) struct Phone(Arc<Mutex<State>>);

thread_local! {
    static PHONE: RefCell<Option<Phone>> = const { RefCell::new(None) };
}

pub(crate) fn installed() -> Option<Phone> {
    PHONE.with(|phone| phone.borrow().clone())
}

impl Phone {
    /// Answers this thread's operations from here on.
    pub(crate) fn plug() -> Self {
        let phone = Self(Arc::new(Mutex::new(State {
            items: Vec::new(),
            unlisted: Vec::new(),
            hides: false,
            relocates: true,
            pretends: false,
            refused: Vec::new(),
            pauses: None,
            after_reads: None,
            fails: Vec::new(),
            corrupts: false,
            answers: usize::MAX,
            free: u64::MAX,
            requests: Vec::new(),
        })));
        for folder in ["mtp://Phone", STORAGE] {
            phone.put(folder, None);
        }
        PHONE.with(|current| *current.borrow_mut() = Some(phone.clone()));
        phone
    }

    fn put(&self, path: &str, content: Option<Vec<u8>>) {
        self.0.lock().unwrap().items.push(Item {
            path: path.into(),
            content,
            modified: 1_600_000_000_000,
        });
    }

    /// Paths below the storage.
    pub(crate) fn folder(&self, path: &str) -> String {
        let path = format!("{STORAGE}/{path}");
        self.put(&path, None);
        path
    }

    pub(crate) fn file(&self, path: &str, content: &[u8]) -> String {
        let path = format!("{STORAGE}/{path}");
        self.put(&path, Some(content.to_vec()));
        path
    }

    pub(crate) fn unlisted_file(&self, path: &str) {
        let path = self.file(path, b"");
        self.0.lock().unwrap().unlisted.push(path);
    }

    pub(crate) fn replace(&self, path: &str, content: &[u8]) {
        let path = format!("{STORAGE}/{path}");
        let mut state = self.0.lock().unwrap();
        state.items.retain(|item| item.path != path);
        drop(state);
        self.put(&path, Some(content.to_vec()));
    }

    pub(crate) fn without_moves(&self) {
        self.0.lock().unwrap().relocates = false;
    }
    pub(crate) fn with_moves(&self) {
        self.0.lock().unwrap().relocates = true;
    }
    pub(crate) fn pretending_to_move(&self) {
        self.0.lock().unwrap().pretends = true;
    }
    pub(crate) fn hiding(&self, hides: bool) {
        self.0.lock().unwrap().hides = hides;
    }
    pub(crate) fn refusing(&self, path: &str) {
        let path = format!("{STORAGE}/{path}");
        self.0.lock().unwrap().refused.push(path);
    }
    pub(crate) fn giving_all(&self) {
        self.0.lock().unwrap().refused.clear();
    }
    pub(crate) fn without(&self, path: &str) {
        let path = format!("{STORAGE}/{path}");
        self.0
            .lock()
            .unwrap()
            .items
            .retain(|item| item.path != path);
    }
    /// Pauses an operation by its flag during the next file it reads.
    pub(crate) fn pausing(&self, flag: Arc<AtomicBool>) {
        self.0.lock().unwrap().pauses = Some(flag);
    }
    /// Has `action` run at the end of the file it gives as the `nth`.
    pub(crate) fn after_read(&self, nth: usize, action: impl FnOnce() + Send + 'static) {
        self.0.lock().unwrap().after_reads = Some((nth, Box::new(action)));
    }
    pub(crate) fn corrupting(&self) {
        self.0.lock().unwrap().corrupts = true;
    }
    pub(crate) fn failing(&self, requests: &[&'static str]) {
        self.0.lock().unwrap().fails = requests.to_vec();
    }
    pub(crate) fn unplugged_after(&self, requests: usize) {
        self.0.lock().unwrap().answers = requests;
    }
    pub(crate) fn with_free(&self, bytes: u64) {
        self.0.lock().unwrap().free = bytes;
    }
    pub(crate) fn requests(&self) -> Vec<&'static str> {
        self.0.lock().unwrap().requests.clone()
    }

    pub(crate) fn content(&self, path: &str) -> Option<Vec<u8>> {
        let state = self.0.lock().unwrap();
        let path = format!("{STORAGE}/{path}");
        let item = state.items.iter().find(|item| item.path == path)?;
        item.content.clone()
    }

    /// Everything below the storage, sorted; folders end with `/`.
    pub(crate) fn tree(&self) -> Vec<String> {
        let state = self.0.lock().unwrap();
        let mut tree: Vec<String> = state
            .items
            .iter()
            .filter_map(|item| {
                let path = item.path.strip_prefix(STORAGE)?.strip_prefix('/')?;
                let end = if item.content.is_none() { "/" } else { "" };
                Some(format!("{path}{end}"))
            })
            .collect();
        tree.sort();
        tree
    }

    fn answer<T>(
        &self,
        request: &'static str,
        run: impl FnOnce(&mut State) -> io::Result<T>,
    ) -> io::Result<T> {
        let mut state = self.0.lock().unwrap();
        if state.answers == 0 {
            return Err(io::Error::new(io::ErrorKind::NotConnected, "unplugged"));
        }
        state.answers -= 1;
        state.requests.push(request);
        if let Some(index) = state.fails.iter().position(|failing| *failing == request) {
            state.fails.remove(index);
            return Err(io::Error::other("the device refused once"));
        }
        run(&mut state)
    }
}

impl State {
    fn shows(&self, item: &Item) -> bool {
        !self.hides || is_within(STORAGE, &item.path)
    }

    fn find(&self, path: &str) -> io::Result<usize> {
        let found = self
            .items
            .iter()
            .position(|item| same_path(&item.path, path) && self.shows(item));
        found.ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    fn free_name(&self, folder: &str, name: &str) -> io::Result<String> {
        let folder = &self.items[self.find(folder)?];
        if folder.content.is_some() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        let path = child(&folder.path, name);
        match self.find(&path) {
            Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
            Err(_) => Ok(path),
        }
    }

    fn move_to(&mut self, path: &str, destination: &str) {
        for item in &mut self.items {
            if is_within(&item.path, path) {
                item.path = format!("{destination}{}", &item.path[path.len()..]);
            }
        }
    }
}

fn entry(item: &Item) -> FileEntry {
    let name = split(&item.path).map_or("Phone".into(), |(_, name)| name);
    FileEntry {
        path: item.path.clone(),
        name,
        is_dir: item.content.is_none(),
        size: item
            .content
            .as_ref()
            .map_or(0, |content| content.len() as u64),
        modified: item.modified,
        ..Default::default()
    }
}

impl PortableSession for Phone {
    fn list(&mut self, folder: &str, cancel: &AtomicBool) -> io::Result<Vec<FileEntry>> {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.answer("list", |state| {
            state.find(folder)?;
            let within = |item: &&Item| {
                split(&item.path).is_some_and(|(parent, _)| same_path(&parent, folder))
            };
            let listed = |item: &&Item| {
                within(item) && state.shows(item) && !state.unlisted.contains(&item.path)
            };
            Ok(state.items.iter().filter(listed).map(entry).collect())
        })
    }

    fn entry(&mut self, path: &str) -> io::Result<FileEntry> {
        self.answer("entry", |state| {
            state.find(path).map(|index| entry(&state.items[index]))
        })
    }

    fn read(
        &mut self,
        path: &str,
        receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let content = self.answer("read", |state| {
            let item = &state.items[state.find(path)?];
            item.content
                .clone()
                .ok_or_else(|| io::ErrorKind::IsADirectory.into())
        })?;
        if self
            .0
            .lock()
            .unwrap()
            .refused
            .iter()
            .any(|item| item == path)
        {
            receive(&content[..content.len() / 2])?;
            return Err(io::Error::other("the device failed"));
        }
        let paused = self.0.lock().unwrap().pauses.take();
        for (index, piece) in content.chunks(1000).enumerate() {
            if let Some(flag) = paused.clone().filter(|_| index == 1) {
                flag.store(true, Ordering::Relaxed);
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    flag.store(false, Ordering::Relaxed);
                });
            }
            receive(piece)?;
        }
        let mut state = self.0.lock().unwrap();
        let action = match state.after_reads.take() {
            Some((1, action)) => Some(action),
            waiting => {
                state.after_reads = waiting.map(|(reads, action)| (reads - 1, action));
                None
            }
        };
        drop(state);
        if let Some(action) = action {
            action();
        }
        Ok(())
    }

    fn write(
        &mut self,
        file: &NewPortableFile<'_>,
        send: &mut dyn FnMut(&mut [u8]) -> io::Result<usize>,
    ) -> io::Result<()> {
        let path = self.answer("write", |state| state.free_name(file.folder, file.name))?;
        let mut content = Vec::new();
        let mut buffer = [0; 1000];
        loop {
            let length = send(&mut buffer)?;
            if length == 0 {
                break;
            }
            content.extend_from_slice(&buffer[..length]);
        }
        assert_eq!(content.len() as u64, file.size, "a device is told the size");
        let mut state = self.0.lock().unwrap();
        if std::mem::take(&mut state.corrupts) {
            content[0] ^= 1;
        }
        state.items.push(Item {
            path,
            content: Some(content),
            modified: file.modified.unwrap_or_default(),
        });
        Ok(())
    }

    fn create_folder(&mut self, folder: &str, name: &str) -> io::Result<()> {
        self.answer("create folder", |state| {
            let path = state.free_name(folder, name)?;
            state.items.push(Item {
                path,
                content: None,
                modified: 0,
            });
            Ok(())
        })
    }

    fn rename(&mut self, path: &str, name: &str) -> io::Result<()> {
        self.answer("rename", |state| {
            let path = state.items[state.find(path)?].path.clone();
            let (folder, former) = split(&path).unwrap();
            let destination = if portable_path::same(&former, name) {
                child(&folder, name)
            } else {
                state.free_name(&folder, name)?
            };
            state.move_to(&path, &destination);
            Ok(())
        })
    }

    fn relocate(&mut self, path: &str, folder: &str) -> io::Result<()> {
        self.answer("relocate", |state| {
            if !state.relocates {
                return Err(io::ErrorKind::Unsupported.into());
            }
            let path = state.items[state.find(path)?].path.clone();
            let destination = state.free_name(folder, &split(&path).unwrap().1)?;
            if state.pretends {
                return Ok(());
            }
            state.move_to(&path, &destination);
            Ok(())
        })
    }

    fn remove(&mut self, path: &str) -> io::Result<()> {
        self.answer("remove", |state| {
            state.find(path)?;
            if state.unlisted.iter().any(|file| is_within(file, path)) {
                return Err(io::ErrorKind::DirectoryNotEmpty.into());
            }
            if state.refused.iter().any(|file| file == path) {
                return Err(io::Error::other("the device refused"));
            }
            state.items.retain(|item| !is_within(&item.path, path));
            Ok(())
        })
    }

    fn free_bytes(&mut self, _: &str) -> io::Result<Option<u64>> {
        self.answer("free", |state| Ok(Some(state.free)))
    }
}
