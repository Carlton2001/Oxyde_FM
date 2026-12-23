//! Bounded codec work: IPC stays on the calling thread, CPU jobs own only bytes.
use super::super::*;
use std::{
    collections::VecDeque,
    io::Cursor,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread::JoinHandle,
};

const MIB: usize = 1024 * 1024;
pub(super) const ZIP_BUFFER: u64 = 256 * MIB as u64;
pub(super) const SOLID_BUFFER: u64 = 128 * MIB as u64;

pub(super) struct Checked<R, T> {
    pub reader: R,
    pub connection: Connection<T>,
    pub since_check: usize,
}
impl<R: Read, T: Exchange> Read for Checked<R, T> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if self.since_check >= MAX_BLOCK {
            notify(&self.connection, Frame::new(Message::Checkpoint))?;
            self.since_check = 0;
        }
        let count = self.reader.read(bytes)?;
        self.since_check += count;
        Ok(count)
    }
}

pub(super) fn threads(turbo: bool) -> usize {
    if turbo {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(16)
    } else {
        1
    }
}

/// What dictionaries, match finders and blocks in flight may take of the memory granted
/// to the worker; the rest covers its queues, buffers and runtime.
pub(super) fn encoder_memory(memory: u64) -> u64 {
    memory - (memory / 4).max(512 * MIB as u64)
}

/// How a 7z is cut for several threads. Memory and processors decide how much is
/// compressed at once, never how blocks are cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SevenPlan {
    level: u32,
    dictionary: usize,
    /// Threads for one stream.
    pub threads: usize,
    /// Solid blocks compressed at once.
    pub blocks: usize,
}
impl SevenPlan {
    pub(super) fn new(level: u32, threads: usize, memory: u64) -> Self {
        let dictionary = match level {
            0..=1 => MIB,
            2..=6 => 16 * MIB,
            _ => 32 * MIB,
        };
        let memory = encoder_memory(memory) as usize;
        let encoder = dictionary * 12 + 32 * MIB;
        let mut plan = Self {
            level,
            dictionary,
            threads: threads.min(memory / encoder).max(1),
            blocks: 1,
        };
        // A solid block holds few chunks: past them, more threads need more blocks, each
        // with its sources and up to as much output.
        let used = plan.threads.min(SOLID_BUFFER as usize / plan.chunk());
        plan.blocks = (threads / used)
            .min(memory / (used * encoder + 2 * SOLID_BUFFER as usize))
            .max(1);
        plan
    }
    fn chunk(&self) -> usize {
        (self.dictionary * 2).max(8 * MIB)
    }
    /// For a stream of `bytes`: one that fills a single chunk needs no other thread.
    pub(super) fn options(&self, bytes: u64) -> sevenz_rust2::encoder_options::Lzma2Options {
        use sevenz_rust2::encoder_options::Lzma2Options;
        let chunk = self.chunk() as u64;
        let threads = bytes.div_ceil(chunk).min(self.threads as u64);
        let mut options = if threads > 1 {
            Lzma2Options::from_level_mt(self.level, threads as u32, chunk)
        } else {
            Lzma2Options::from_level(self.level)
        };
        options.set_dictionary_size(self.dictionary as u32);
        options
    }
}

struct Job<T> {
    result: mpsc::Receiver<io::Result<T>>,
    /// Set when the job's output is no longer wanted, such as on cancellation.
    abandoned: Arc<AtomicBool>,
}
impl<T> Job<T> {
    fn wait(&self, checkpoint: &dyn Fn() -> io::Result<()>) -> io::Result<T> {
        loop {
            checkpoint()?;
            match self.result.recv_timeout(Duration::from_millis(5)) {
                Ok(result) => return result,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::other("Archive encoder disconnected"))
                }
            }
        }
    }
}
impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        // The encoder checks this between chunks: the pool does not finish a
        // whole compression nobody will read.
        self.abandoned.store(true, Ordering::Relaxed);
    }
}

type Task = Box<dyn FnOnce() + Send>;

/// Encoder threads reused across members: a thread per member cost about
/// 50 µs each, more than encoding a small file. Threads are added while more
/// jobs are pending than there are threads, so admission still bounds them.
struct Pool {
    sender: Option<mpsc::Sender<Task>>,
    receiver: Arc<std::sync::Mutex<mpsc::Receiver<Task>>>,
    workers: Vec<JoinHandle<()>>,
}
impl Pool {
    fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            sender: Some(sender),
            receiver: Arc::new(std::sync::Mutex::new(receiver)),
            workers: Vec::new(),
        }
    }
    fn run(&mut self, pending: usize, task: Task) -> io::Result<()> {
        if self.workers.len() < pending {
            let receiver = self.receiver.clone();
            self.workers.push(
                std::thread::Builder::new()
                    .name("archive-encode".into())
                    .spawn(move || loop {
                        let task = receiver
                            .lock()
                            .map_err(|_| ())
                            .and_then(|r| r.recv().map_err(|_| ()));
                        let Ok(task) = task else { break };
                        // A panicking job drops its result sender: drain_one
                        // reports it, and the thread stays for the next job.
                        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
                    })?,
            );
        }
        self.sender
            .as_ref()
            .ok_or_else(|| io::Error::other("Archive encoder stopped"))?
            .send(task)
            .map_err(|_| io::Error::other("Archive encoder disconnected"))
    }
}
impl Drop for Pool {
    fn drop(&mut self) {
        self.sender = None;
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

pub(super) struct ZipJobs {
    // Jobs drop first: abandoned, the pool skips their remaining chunks.
    jobs: VecDeque<(usize, Job<Vec<u8>>)>,
    memory: usize,
    /// Estimate for sources, results and encoders.
    limit: u64,
    pool: Pool,
}
impl ZipJobs {
    pub(super) fn new(memory: u64) -> Self {
        Self {
            jobs: VecDeque::new(),
            memory: 0,
            limit: memory / 4 * 3,
            pool: Pool::new(),
        }
    }
    pub(super) fn full(&self, size: u64, count: usize) -> bool {
        !self.jobs.is_empty()
            && (self.jobs.len() >= count
                || self.memory as u64 + size * 3 + 8 * MIB as u64 > self.limit)
    }
    pub(super) fn push(&mut self, entry: Entry, bytes: Vec<u8>, level: i64) -> io::Result<()> {
        // Vec growth can retain twice the encoded capacity for incompressible
        // DEFLATE data. Include it instead of assuming output <= source bytes.
        let memory = bytes.len() * 3 + 8 * MIB;
        let (sender, result) = mpsc::sync_channel(1);
        let abandoned = Arc::new(AtomicBool::new(false));
        let encoder_abandoned = abandoned.clone();
        let task: Task = Box::new(move || {
            let result = (|| {
                let mut writer = zip::ZipWriter::new(Cursor::new(Vec::with_capacity(
                    bytes.len() + bytes.len() / 100 + 65536,
                )));
                let options = super::zip_options(&entry, level);
                if entry.directory {
                    writer
                        .add_directory(format!("{}/", entry.name.trim_end_matches('/')), options)
                        .map_err(io::Error::other)?;
                } else {
                    writer
                        .start_file(entry.name, options)
                        .map_err(io::Error::other)?;
                    for chunk in bytes.chunks(MIB) {
                        if encoder_abandoned.load(Ordering::Relaxed) {
                            return Err(io::ErrorKind::Interrupted.into());
                        }
                        writer.write_all(chunk)?;
                    }
                }
                Ok(writer.finish().map_err(io::Error::other)?.into_inner())
            })();
            let _ = sender.send(result);
        });
        self.pool.run(self.jobs.len() + 1, task)?;
        self.memory += memory;
        self.jobs.push_back((memory, Job { result, abandoned }));
        Ok(())
    }
    pub(super) fn drain_one<W: Write + Seek>(
        &mut self,
        writer: &mut zip::ZipWriter<W>,
        checkpoint: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<()> {
        let Some((memory, job)) = self.jobs.pop_front() else {
            return Ok(());
        };
        let bytes = job.wait(checkpoint)?;
        self.memory -= memory;
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(io::Error::other)?;
        let file = archive.by_index(0).map_err(io::Error::other)?;
        writer.raw_copy_file(file).map_err(io::Error::other)
    }
    pub(super) fn drain<W: Write + Seek>(
        &mut self,
        writer: &mut zip::ZipWriter<W>,
        checkpoint: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<()> {
        while !self.jobs.is_empty() {
            self.drain_one(writer, checkpoint)?;
        }
        Ok(())
    }
}

/// The files of one solid block, whole in memory.
pub(super) type Solid = Vec<(sevenz_rust2::ArchiveEntry, Vec<u8>)>;

/// Solid 7z blocks compressed away from the archive, then appended in order: the archive
/// has the same blocks as when they are compressed one after the other.
pub(super) struct SolidJobs {
    // Jobs drop first, as for ZIP.
    jobs: VecDeque<Job<sevenz_rust2::PreparedBlock>>,
    pool: Pool,
}
impl SolidJobs {
    pub(super) fn new() -> Self {
        Self {
            jobs: VecDeque::new(),
            pool: Pool::new(),
        }
    }
    fn push(
        &mut self,
        methods: Vec<sevenz_rust2::EncoderConfiguration>,
        solid: Solid,
    ) -> io::Result<()> {
        let (sender, result) = mpsc::sync_channel(1);
        let abandoned = Arc::new(AtomicBool::new(false));
        let encoder_abandoned = abandoned.clone();
        let task: Task = Box::new(move || {
            let (entries, readers): (Vec<_>, Vec<_>) = solid
                .into_iter()
                .map(|(entry, data)| {
                    let reader = Wanted {
                        reader: Cursor::new(data),
                        abandoned: encoder_abandoned.clone(),
                    };
                    (entry, sevenz_rust2::SourceReader::new(reader))
                })
                .unzip();
            let block = sevenz_rust2::prepare_block(Arc::new(methods), entries, readers);
            let _ = sender.send(block.map_err(io::Error::other));
        });
        self.pool.run(self.jobs.len() + 1, task)?;
        self.jobs.push_back(Job { result, abandoned });
        Ok(())
    }
    /// Compresses a block beside the previous ones if the plan has room for several, or
    /// straight into the archive.
    pub(super) fn compress<W: Write + Seek, T: Exchange>(
        &mut self,
        plan: SevenPlan,
        methods: Vec<sevenz_rust2::EncoderConfiguration>,
        solid: Solid,
        writer: &mut sevenz_rust2::ArchiveWriter<W>,
        connection: &Connection<T>,
        checkpoint: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<()> {
        self.drain_to(plan.blocks - 1, writer, checkpoint)?;
        if solid.is_empty() {
            return Ok(());
        }
        if plan.blocks > 1 {
            return self.push(methods, solid);
        }
        let (entries, readers): (Vec<_>, Vec<_>) = solid
            .into_iter()
            .map(|(entry, data)| {
                let reader = Checked {
                    reader: Cursor::new(data),
                    connection: connection.clone(),
                    since_check: MAX_BLOCK,
                };
                (entry, sevenz_rust2::SourceReader::new(reader))
            })
            .unzip();
        writer.set_content_methods(methods);
        writer
            .push_archive_entries(entries, readers)
            .map_err(io::Error::other)?;
        Ok(())
    }
    /// Appends the oldest blocks until at most `pending` are left.
    pub(super) fn drain_to<W: Write + Seek>(
        &mut self,
        pending: usize,
        writer: &mut sevenz_rust2::ArchiveWriter<W>,
        checkpoint: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<()> {
        while self.jobs.len() > pending {
            let Some(job) = self.jobs.pop_front() else {
                break;
            };
            writer
                .push_prepared_block(job.wait(checkpoint)?)
                .map_err(io::Error::other)?;
        }
        Ok(())
    }
}

/// Stops feeding an encoder whose block is no longer wanted.
struct Wanted {
    reader: Cursor<Vec<u8>>,
    abandoned: Arc<AtomicBool>,
}
impl Read for Wanted {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if self.abandoned.load(Ordering::Relaxed) {
            return Err(io::Error::other("Archive encoder abandoned"));
        }
        self.reader.read(bytes)
    }
}

#[cfg(test)]
#[path = "tests/parallel.rs"]
mod tests;
