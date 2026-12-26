# Linux names and paths

In shared code on Linux, `/` is the only separator, `\` is an ordinary character, and names differing only by case are two items, except on filesystems ignoring case. Windows rules are grouped under `cfg(windows)`.

## Rules

- **Separator**: `std::path::is_separator` for every native path: a folder `a\b` is one breadcrumb step, tab title and completion step.
- **Comparison**: byte for byte outside Windows (`paths_match`).
- **New archive name**: empty, `.`, `..` and `/` are refused, as in Nautilus.
- **Case-only rename** on a caseless system: refused, as in Nautilus; no two-step rename.
- **Copies to a phone**: characters Android refuses become `_` ([phones](../system/volumes.md#phones-and-cameras-through-gvfs)).
- **Archives**: internal `\` is read as `/` and Windows-incompatible names are refused. Changing this needs Windows tests.

## Case per folder

`Platform::file_name_rules` decides the collisions announced before a copy.

| Target | Rule |
| --- | --- |
| `casefold` folder (ext4, f2fs, tmpfs) | Caseless, ignoring Unicode normalization |
| vfat, exFAT, SMB/CIFS | Caseless |
| Others, FUSE included | Case-sensitive |

Erring towards caseless only announces one conflict too many.

## Remaining gap

ntfs3 with `nocase` and lowntfs-3g with `ignore_case` are treated as case-sensitive: the copy fails, without loss.

## Image tests and pitfalls

- `OXYDE_TEST_CASELESS=<mounts>`, `OXYDE_TEST_CASEFOLD=<+F folder>:<ordinary folder>`.
- A casefold image: `mkfs.ext4 -O casefold -E root_owner=$(id -u):$(id -g)`, then `chattr +F` on an empty folder.
- vfat mounted by UDisks (`utf8`) also ignores the case of accented letters.
- `FS_IOC_GETFLAGS` refuses an `O_PATH` descriptor: reopen `.` for reading to read the `casefold` flag.
