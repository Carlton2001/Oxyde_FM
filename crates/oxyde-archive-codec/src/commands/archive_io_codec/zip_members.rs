//! The content of a ZIP's members, sent in the archive's order over the ordinary protocol.
//!
//! With Turbo, whole members are decoded ahead on several threads. The thread of the
//! conversation reads their compressed bytes and sends their content; the others receive
//! bytes and return bytes, and reach neither the broker nor the budget. Whatever a member
//! holds, both ways open it, read it and refuse it with the same code, and a refusal is
//! reported when its turn comes: the parent cannot tell them apart.
use super::*;
use crate::models::error::ArchiveLimitFailure;
use std::{
    collections::VecDeque,
    io::SeekFrom,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
    },
    thread::Scope,
    time::Instant,
};
use zip::{read::ZipArchiveMetadata, result::ZipError, CompressionMethod, ZipArchive};

/// Members decoded ahead, together: compressed bytes, content and decoders. One total for
/// all threads, well below the gigabyte of the worker.
const AHEAD_MEMORY: u64 = 256 * 1024 * 1024;
/// A larger member streams, as every member does without Turbo.
const MEMBER_MEMORY: u64 = 160 * 1024 * 1024;
/// A Deflate decoder and the buffers around it. Other methods let the archive choose the
/// size of their dictionary: they stream, one at a time.
const DECODER_MEMORY: u64 = 256 * 1024;
/// What encryption and Deflate may add to a member of any size, and 0.1 % of a large one.
const OVERHEAD: u64 = 1024;
const MAX_THREADS: usize = 16;
const PIECE: usize = 64 * 1024;
/// Decoded faster than the parent creates its file: nothing to gain ahead of it.
const QUICK: u64 = 64 * 1024;
/// How late a change of Turbo may be seen while no member keeps this thread waiting.
const REFRESH: Duration = Duration::from_millis(100);

// The worker is an executable of its own, which an antivirus reads whole at each launch:
// 270 KB more cost 40 ms per archive. The decoders of all methods are compiled for each
// type of reader, and again in each crate that instantiates them. So everything that reads
// a ZIP is here, with one type of reader and nothing generic over the conversation.
pub(super) trait Source: Read + Seek + Send {}
impl<T: Read + Seek + Send> Source for T {}
type Archive = ZipArchive<Box<dyn Source>>;

pub(super) fn read_archive(source: Box<dyn Source>) -> io::Result<Archive> {
    ZipArchive::new(source).map_err(io::Error::other)
}
/// What the manifest says of a member.
/// `extras`: how much of them may still be told.
pub(super) fn described(
    archive: &mut Archive,
    index: usize,
    extras: &mut usize,
) -> io::Result<Entry> {
    let entry = archive.by_index_raw(index).map_err(io::Error::other)?;
    let mut meta = meta(index, &entry)?;
    if *extras != 0 {
        let usual = member_attributes::usual(entry.is_dir());
        // Many programs write UTF-8 without the flag that tells it, needless for the name.
        let comment = std::str::from_utf8(entry.comment_raw()).unwrap_or(entry.comment());
        let told = Extras::of_windows(entry.external_attributes(), usual, comment);
        meta.extras = told.told(extras);
    }
    Ok(meta)
}

/// The first member of `members`, those of `archive`, whose name its directory gives again:
/// the reader kept the last one in its place, and forgot the others.
pub(super) fn repeated<'a>(archive: Archive, members: &'a [Entry]) -> io::Result<&'a Entry> {
    const HEADER: usize = 46;
    let mut next = archive.central_directory_start();
    let metadata = archive.metadata();
    let mut directory = archive.into_inner();
    for (index, member) in members.iter().enumerate() {
        let kept = metadata.entry(index).map_err(io::Error::other)?;
        // Until then each record follows the one before.
        if kept.central_header_start() != next {
            return Ok(member);
        }
        let mut header = [0; HEADER];
        directory.seek(SeekFrom::Start(next))?;
        directory.read_exact(&mut header)?;
        // The name, the extra field and the comment.
        let lengths = header[28..34].chunks_exact(2);
        let lengths = lengths.map(|it| u64::from(u16::from_le_bytes([it[0], it[1]])));
        next += HEADER as u64 + lengths.sum::<u64>();
    }
    Err(invalid())
}

/// The folders of a whole manifest, those that only look like links included.
pub(super) fn keep_real_folders(members: &mut [Entry]) {
    let folders: Vec<bool> = members
        .iter()
        .map(|member| member.name.ends_with(['/', '\\']))
        .collect();
    member_attributes::keep_real_folders(members, |index| folders[index]);
}

/// The conversation with the parent.
trait Parent {
    fn turbo(&self) -> io::Result<bool>;
    fn notify(&self, frame: Frame) -> io::Result<()>;
    fn checkpoint(&self) -> io::Result<()>;
    /// Streams a member, with the pace and the checks every format has.
    fn copy(&self, meta: &Entry, content: &mut dyn Read) -> io::Result<()>;
}
struct Conversation<'a, T> {
    connection: &'a Connection<T>,
    budget: &'a ArchiveBudget,
    checkpoint: &'a dyn Fn() -> io::Result<()>,
}
impl<T: Exchange> Parent for Conversation<'_, T> {
    fn turbo(&self) -> io::Result<bool> {
        Ok(self.connection.lock().map_err(|_| invalid())?.turbo())
    }
    fn notify(&self, frame: Frame) -> io::Result<()> {
        notify(self.connection, frame)
    }
    fn checkpoint(&self) -> io::Result<()> {
        self.budget.checkpoint(self.checkpoint)
    }
    fn copy(&self, meta: &Entry, content: &mut dyn Read) -> io::Result<()> {
        copy_entry(self.connection, meta, content, self.budget, self.checkpoint)
    }
}

/// Sends the content of `selection`, or of every member.
pub(super) fn send<T: Exchange>(
    connection: &Connection<T>,
    archive: &mut Archive,
    selection: Option<usize>,
    skips: bool,
    password: Option<&ArchiveSecret>,
    budget: &ArchiveBudget,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<(), CommandError> {
    let parent = Conversation {
        connection,
        budget,
        checkpoint,
    };
    send_members(&parent, archive, selection, skips, password, budget)
}

fn send_members(
    parent: &dyn Parent,
    archive: &mut Archive,
    selection: Option<usize>,
    skips: bool,
    password: Option<&ArchiveSecret>,
    budget: &ArchiveBudget,
) -> Result<(), CommandError> {
    let mut output = Output {
        parent,
        budget,
        password_proven: false,
        skips,
        checked: Instant::now(),
    };
    if let Some(index) = selection {
        return output.stream(archive, index, password);
    }
    let board = Board::default();
    std::thread::scope(|scope| {
        let mut ahead = Ahead::new(scope, archive.metadata(), password, &board);
        for index in 0..archive.len() {
            let turbo = parent.turbo()?;
            // Alone, a member gains nothing from another thread: streaming it overlaps more.
            let last = index + 1 == archive.len();
            let member = turbo.then(|| Member::admitted(archive, index)).flatten();
            let Some(member) = member
                .filter(|member| !ahead.queue.is_empty() || !(last || member.quick()))
                .filter(|_| ahead.staffed())
            else {
                ahead.send_all(&mut output)?;
                output.stream(archive, index, password)?;
                continue;
            };
            while ahead.full(member.memory) {
                ahead.send_first(&mut output)?;
            }
            ahead.push(archive, member)?;
            while ahead.first_is_ready() {
                ahead.send_first(&mut output)?;
            }
        }
        ahead.send_all(&mut output)
    })
}

enum Refusal {
    Open(ZipError),
    Content(io::Error),
}

impl Refusal {
    /// Whether the stored data is at fault, and not a limit or a method unknown here.
    fn is_damage(&self) -> bool {
        match self {
            Self::Open(error) => matches!(error, ZipError::InvalidArchive(_)),
            Self::Content(error) => {
                !matches!(
                    error.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::TimedOut
                ) && ArchiveLimitFailure::from_message(&error.to_string()).is_none()
            }
        }
    }
}

fn open<'a>(
    archive: &'a mut Archive,
    index: usize,
    encrypted: bool,
    password: Option<&ArchiveSecret>,
) -> Result<zip::read::ZipFile<'a, Box<dyn Source>>, Refusal> {
    match (encrypted, password) {
        (true, Some(password)) => archive.by_index_decrypt(index, password.expose().as_bytes()),
        _ => archive.by_index(index),
    }
    .map_err(Refusal::Open)
}

struct Output<'a> {
    parent: &'a dyn Parent,
    budget: &'a ArchiveBudget,
    /// Set once a member decoded with the password: a later checksum error is damage.
    password_proven: bool,
    /// A member whose data is damaged is told, and the next ones are sent.
    skips: bool,
    checked: Instant,
}
impl Output<'_> {
    fn stream(
        &mut self,
        archive: &mut Archive,
        index: usize,
        password: Option<&ArchiveSecret>,
    ) -> Result<(), CommandError> {
        let encrypted = archive
            .by_index_raw(index)
            .map_err(io::Error::other)?
            .encrypted();
        let sent = open(archive, index, encrypted, password).and_then(|mut entry| {
            let meta = meta(index, &entry).map_err(Refusal::Content)?;
            self.parent
                .copy(&meta, &mut entry)
                .map_err(Refusal::Content)
        });
        self.settle(index as u64, encrypted, sent)
    }
    fn send(
        &mut self,
        member: &Member,
        decoded: Result<Vec<u8>, Refusal>,
    ) -> Result<(), CommandError> {
        let sent = decoded.and_then(|content| {
            self.send_content(&member.meta, &content)
                .map_err(Refusal::Content)
        });
        self.settle(member.meta.id, member.encrypted, sent)
    }
    /// Each frame is a rendezvous where the parent cancels, pauses and checks its deadline.
    fn send_content(&mut self, meta: &Entry, content: &[u8]) -> io::Result<()> {
        if self.checked.elapsed() >= REFRESH {
            self.check()?;
        }
        let id = meta.id;
        self.parent.notify(Frame::new(Message::Begin { id }))?;
        let mut offset = 0;
        for block in content.chunks(MAX_BLOCK) {
            self.budget.charge_written(block.len())?;
            self.parent
                .notify(Frame::data(Message::Chunk { id, offset }, block.to_vec()))?;
            offset += block.len() as u64;
        }
        self.budget.check_time()?;
        self.parent.notify(Frame::new(Message::End { id }))
    }
    fn check(&mut self) -> io::Result<()> {
        self.parent.checkpoint()?;
        self.checked = Instant::now();
        Ok(())
    }
    fn settle(
        &mut self,
        id: u64,
        encrypted: bool,
        sent: Result<(), Refusal>,
    ) -> Result<(), CommandError> {
        // Until a member decoded with the password, it may be the one at fault.
        let skips = self.skips && (!encrypted || self.password_proven);
        match sent {
            Err(refusal) if skips && refusal.is_damage() => {
                // The data is at fault, unless the conversation is, which this then tells.
                self.budget.check_time()?;
                Ok(self.parent.notify(Frame::new(Message::Damaged { id }))?)
            }
            Ok(()) => {
                self.password_proven |= encrypted;
                Ok(())
            }
            Err(Refusal::Open(error)) => Err(match archive_password::zip_failure(&error) {
                Some(failure) => failure.into(),
                None => io::Error::other(error).into(),
            }),
            // ZipCrypto accepts one wrong password in 256: the checksum then refuses it.
            // Once the password has decoded a member, it is the archive that is damaged,
            // and asking for the password again would never end.
            Err(Refusal::Content(error))
                if encrypted
                    && !self.password_proven
                    && error.to_string().contains("Invalid checksum") =>
            {
                Err(ArchivePasswordFailure::Wrong.into())
            }
            Err(Refusal::Content(error)) => Err(error.into()),
        }
    }
}

fn meta<R: Read>(index: usize, entry: &zip::read::ZipFile<'_, R>) -> io::Result<Entry> {
    let mut meta = empty_entry(
        index as u64,
        entry.name().map_err(io::Error::other)?.into_owned(),
        entry.is_dir(),
        entry.size(),
    );
    set_special(&mut meta, member_attributes::zip_special(entry));
    meta.mode = member_attributes::permissions(member_attributes::zip_mode(entry));
    meta.modified = zip_time::from_zip(entry);
    Ok(meta)
}

struct Member {
    index: usize,
    meta: Entry,
    encrypted: bool,
    start: u64,
    compressed: u64,
    /// What it holds until its content is sent, from the sizes the archive declares:
    /// decoding stops at them.
    memory: u64,
}
impl Member {
    /// `None` streams the member, which also reports what is wrong with its header.
    fn admitted(archive: &mut Archive, index: usize) -> Option<Self> {
        let entry = archive.by_index_raw(index).ok()?;
        if !matches!(
            entry.compression(),
            CompressionMethod::Stored | CompressionMethod::Deflated
        ) {
            return None;
        }
        // The data of a folder is never read. One that has some is not worth a difference.
        if entry.is_dir() && entry.compressed_size() != 0 {
            return None;
        }
        // It would be read whole, where streaming stops at the end of the content: members
        // that claim each other's bytes would multiply the reads.
        let needed = entry.size().saturating_add(entry.size() / 1000 + OVERHEAD);
        if entry.compressed_size() > needed {
            return None;
        }
        let meta = meta(index, &entry).ok()?;
        // Its data is not its content.
        if !has_content(&meta) {
            return None;
        }
        let memory = entry
            .size()
            .checked_add(entry.compressed_size())?
            .checked_add(DECODER_MEMORY)
            .filter(|memory| *memory <= MEMBER_MEMORY)?;
        Some(Self {
            index,
            meta,
            encrypted: entry.encrypted(),
            start: entry.data_start()?,
            compressed: entry.compressed_size(),
            memory,
        })
    }
    fn quick(&self) -> bool {
        self.meta.size <= QUICK
    }
}

/// The compressed bytes of one member, at their place in the archive. Anything else asked
/// of it is refused.
struct Span {
    start: u64,
    bytes: Vec<u8>,
    cursor: u64,
}
impl Read for Span {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let from = self
            .cursor
            .checked_sub(self.start)
            .and_then(|from| usize::try_from(from).ok())
            .and_then(|from| self.bytes.get(from..))
            .ok_or_else(invalid)?;
        let count = from.len().min(output.len());
        output[..count].copy_from_slice(&from[..count]);
        self.cursor += count as u64;
        Ok(count)
    }
}
impl Seek for Span {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.cursor = match position {
            SeekFrom::Start(offset) => offset,
            SeekFrom::Current(delta) => {
                self.cursor.checked_add_signed(delta).ok_or_else(invalid)?
            }
            SeekFrom::End(_) => return Err(invalid()),
        };
        Ok(self.cursor)
    }
}

/// What a decoding thread receives: bytes, and what the archive says of them.
struct Task {
    span: Span,
    index: usize,
    directory: bool,
    encrypted: bool,
    size: usize,
}
impl Task {
    fn run(
        self,
        metadata: &Arc<ZipArchiveMetadata>,
        password: Option<&ArchiveSecret>,
        abandoned: &AtomicBool,
    ) -> Decoded {
        let Self {
            span,
            index,
            directory,
            encrypted,
            size,
        } = self;
        // SAFETY: the reader serves bytes of the source the metadata was read from, at the
        // same offsets, and refuses all others. The function is only unsafe because a
        // reader could belong to another archive, which would decode wrong bytes.
        let mut archive: Archive = unsafe {
            ZipArchive::unsafe_new_with_metadata(Box::new(span) as _, Arc::clone(metadata))
        };
        open(&mut archive, index, encrypted, password).and_then(|mut entry| {
            if directory {
                return Ok(Vec::new());
            }
            read_member(&mut entry, size, abandoned).map_err(Refusal::Content)
        })
    }
}

/// Reads exactly `size` bytes, then the end, where the checksum is verified. Never holds
/// more than the declared size, whatever the member decodes to.
fn read_member(input: &mut impl Read, size: usize, abandoned: &AtomicBool) -> io::Result<Vec<u8>> {
    let mut content = vec![0; size];
    let mut filled = 0;
    loop {
        if abandoned.load(Ordering::Relaxed) {
            return Err(io::Error::other("Archive decoder abandoned"));
        }
        let mut beyond = [0];
        let end = size.min(filled + PIECE);
        let piece = if filled == size {
            &mut beyond[..]
        } else {
            &mut content[filled..end]
        };
        match input.read(piece)? {
            0 if filled == size => return Ok(content),
            0 => return Err(invalid()),
            _ if filled == size => return Err(invalid()),
            count => filled += count,
        }
    }
}

type Decoded = Result<Vec<u8>, Refusal>;

/// Where the threads take their tasks and leave what they decoded.
#[derive(Default)]
struct Board {
    posts: Mutex<Posts>,
    task: Condvar,
    decoded: Condvar,
    abandoned: AtomicBool,
}
#[derive(Default)]
struct Posts {
    tasks: VecDeque<Task>,
    /// By member: no more than the queue holds.
    decoded: Vec<(usize, Decoded)>,
}
impl Board {
    fn lock(&self) -> MutexGuard<'_, Posts> {
        self.posts.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn post(&self, task: Task) {
        self.lock().tasks.push_back(task);
        self.task.notify_one();
    }
    /// The next task, or `None` once nothing is wanted any more.
    fn next(&self) -> Option<Task> {
        let mut posts = self.lock();
        loop {
            if self.abandoned.load(Ordering::Relaxed) {
                return None;
            }
            if let Some(task) = posts.tasks.pop_front() {
                return Some(task);
            }
            posts = self
                .task
                .wait(posts)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
    fn answer(&self, index: usize, decoded: Decoded) {
        self.lock().decoded.push((index, decoded));
        self.decoded.notify_one();
    }
    fn take(&self, index: usize, wait: Duration) -> Option<Decoded> {
        let find = |posts: &mut Posts| {
            let place = posts.decoded.iter().position(|(of, _)| *of == index)?;
            Some(posts.decoded.swap_remove(place).1)
        };
        let mut posts = self.lock();
        let found = find(&mut posts);
        if found.is_some() || wait.is_zero() {
            return found;
        }
        let waited = self.decoded.wait_timeout(posts, wait);
        find(&mut waited.unwrap_or_else(PoisonError::into_inner).0)
    }
    fn abandon(&self) {
        // Under the lock: a thread about to wait would miss it.
        let _posts = self.lock();
        self.abandoned.store(true, Ordering::Relaxed);
        self.task.notify_all();
    }
}

struct Ahead<'scope, 'env> {
    scope: &'scope Scope<'scope, 'env>,
    metadata: Arc<ZipArchiveMetadata>,
    password: Option<&'env ArchiveSecret>,
    board: &'env Board,
    queue: VecDeque<Member>,
    /// What the first of the queue gave, once it is there.
    ready: Option<Decoded>,
    memory: u64,
    threads: usize,
    started: usize,
}
impl<'scope, 'env> Ahead<'scope, 'env> {
    fn new(
        scope: &'scope Scope<'scope, 'env>,
        metadata: Arc<ZipArchiveMetadata>,
        password: Option<&'env ArchiveSecret>,
        board: &'env Board,
    ) -> Self {
        Self {
            scope,
            metadata,
            password,
            board,
            queue: VecDeque::new(),
            ready: None,
            memory: 0,
            threads: std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(MAX_THREADS),
            started: 0,
        }
    }
    /// Twice the threads, so that none waits while the oldest member is being sent.
    fn full(&self, memory: u64) -> bool {
        !self.queue.is_empty()
            && (self.queue.len() >= self.threads * 2 || self.memory + memory > AHEAD_MEMORY)
    }
    fn push(&mut self, archive: &mut Archive, member: Member) -> io::Result<()> {
        self.memory += member.memory;
        // Bytes missing at the end of the archive are left to the decoder to refuse.
        let read = (|| {
            let mut bytes = Vec::new();
            bytes.try_reserve_exact(usize::try_from(member.compressed).map_err(|_| invalid())?)?;
            archive
                .by_index_raw(member.index)
                .map_err(io::Error::other)?
                .read_to_end(&mut bytes)?;
            Ok(bytes)
        })();
        match read {
            // Waits for its turn, as a refusal of the decoder does.
            Err(error) => self
                .board
                .answer(member.index, Err(Refusal::Content(error))),
            Ok(bytes) => self.board.post(Task {
                span: Span {
                    start: member.start,
                    bytes,
                    cursor: 0,
                },
                index: member.index,
                directory: member.meta.directory,
                encrypted: member.encrypted,
                size: usize::try_from(member.meta.size).map_err(|_| invalid())?,
            }),
        }
        self.queue.push_back(member);
        Ok(())
    }
    /// Starts one more thread while members wait. `false` when the system refused them all.
    fn staffed(&mut self) -> bool {
        if self.started < self.threads.min(self.queue.len() + 1) && self.start().is_err() {
            self.threads = self.started;
        }
        self.started != 0
    }
    fn start(&mut self) -> io::Result<()> {
        let metadata = Arc::clone(&self.metadata);
        let (password, board) = (self.password, self.board);
        std::thread::Builder::new()
            .name("archive-decode".into())
            .spawn_scoped(self.scope, move || {
                while let Some(task) = board.next() {
                    let index = task.index;
                    // A decoder that panics is a failure of its member, never a silence.
                    let decoded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        task.run(&metadata, password, &board.abandoned)
                    }));
                    let decoded = decoded.unwrap_or_else(|_| Err(Refusal::Content(stopped())));
                    board.answer(index, decoded);
                }
            })?;
        self.started += 1;
        Ok(())
    }
    fn first_is_ready(&mut self) -> bool {
        self.wait_first(Duration::ZERO)
    }
    fn wait_first(&mut self, wait: Duration) -> bool {
        if let (None, Some(first)) = (&self.ready, self.queue.front()) {
            self.ready = self.board.take(first.index, wait);
        }
        self.ready.is_some()
    }
    fn send_first(&mut self, output: &mut Output<'_>) -> Result<(), CommandError> {
        while !self.first_is_ready() && !self.queue.is_empty() {
            // Computing without a request: the conversation stays alive meanwhile.
            output.check()?;
            self.wait_first(Duration::from_millis(5));
        }
        let (Some(member), Some(decoded)) = (self.queue.pop_front(), self.ready.take()) else {
            return Err(stopped().into());
        };
        output.send(&member, decoded)?;
        self.memory -= member.memory;
        Ok(())
    }
    fn send_all(&mut self, output: &mut Output<'_>) -> Result<(), CommandError> {
        while !self.queue.is_empty() {
            self.send_first(output)?;
        }
        Ok(())
    }
}
/// Members left are no longer wanted. The threads end with the scope, between two pieces.
impl Drop for Ahead<'_, '_> {
    fn drop(&mut self) {
        self.board.abandon();
    }
}

fn stopped() -> io::Error {
    io::Error::other("Archive decoder stopped")
}

#[cfg(test)]
#[path = "tests/zip_members.rs"]
mod tests;
