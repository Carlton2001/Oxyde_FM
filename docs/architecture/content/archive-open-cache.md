# Linux cache of files opened from an archive

Opening a file inside an archive extracts it into a cache entry and hands it to the associated application. Windows keeps its own cache with authenticated recovery.

## Bounds and eviction

| Bound | Value |
| --- | --- |
| Total | 1 GiB, 512 entries |
| Per file | 256 MiB |
| Closed, intact entry | Leaves after 7 days, or 60 s under pressure, oldest first |

A modified or open copy, or one without ownership proof, stays.

## Rules

- The marker of each entry is read first, sharing the file: an entry too recent to leave is not examined, as its files could not be opened meanwhile.
- **Location**: `$XDG_CACHE_HOME/Oxyde`, private to the user; `data/cache` in portable mode. Not a shared `/tmp`, which another account could block.
- **Proof of closure**: a write lease (`F_SETLEASE`, `F_WRLCK`) on every file of the entry, marker included. The kernel grants it only without any other open description or mapping; `flock` proves nothing of the kind.
- A file open elsewhere keeps the whole entry. Leases are rechecked just before deletion.
- A broken lease signals `SIGURG`, ignored by default, with no recipient: `SIGIO` would kill Oxyde.
- Without leases (FUSE, NFS), nothing is evicted.
- Deletion is by held object: a replacement at the same path is kept.
- An entry never holds a link: one of the archive opens [the file it leads to](../files/links.md#links-in-archives). Content is hashed with BLAKE3, entries hold one file, and preparations are protected by an open marker (resumed 60 s after a crash).

`Platform::confirm_cache_cleanup` does nothing on Windows.

## Limits and pitfalls

- An application that reads then closes the file (most editors) is invisible: its copy can leave under pressure. A modified copy is protected by its hash, and LibreOffice's lock file protects the entry.
- A process being launched shares all descriptors until `exec`, so a lease can be refused for a few milliseconds: eviction retries twice.
- Opening a leased file with `O_NONBLOCK` returns `EWOULDBLOCK` and still starts breaking the lease.
- A memory mapping prevents the lease even after its descriptor closes; an `O_PATH` descriptor does not.
