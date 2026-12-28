# Linux names and paths

In shared code on Linux, `/` is the only separator, `\` is an ordinary character, and names differing only by case are two items, except on filesystems ignoring case. Windows rules are grouped under `cfg(windows)`.

## Rules

- **Separator**: `std::path::is_separator` for every native path: a folder `a\b` is one breadcrumb step, tab title and completion step.
- **Comparison**: byte for byte outside Windows (`paths_match`).
- **New archive name**: empty, `.`, `..` and `/` are refused, as in Nautilus.
- **Case-only rename** on a caseless system: refused, as in Nautilus; no two-step rename.
- **Copies to a phone**: characters Android refuses become `_` ([phones](../system/volumes.md#phones-and-cameras-through-gvfs)).
- **Archives**: internal `\` is read as `/` and Windows-incompatible names are refused. Changing this needs Windows tests.

## Free names

`systems/transfer_naming.rs` (`FreeNames`) names the items a transfer cannot call as their source, in the first free of these forms:

| Case | Names |
| --- | --- |
| Kept with the item already there | `note (2).txt`, `note (3).txt` |
| Copied beside its source | `note - Copy.txt`, `note - Copy (2).txt`, in the user's language |

- The extension stays last, compound ones included (`a (2).tar.gz`). A folder and a name starting with its only dot have none.
- A name past the limit of the system loses the end of its stem, between two characters. A name that is not Unicode keeps its bytes.
- A free name is free in the folder and among the items of the operation, whatever the case. The folder is known by the rules of its volume: `D` and `d` are one on Windows and on a phone.

## Case per folder

`Platform::file_name_rules` decides which items of a transfer have [one name](operations.md#conflicts-and-integrity).

| Target | Rule |
| --- | --- |
| `casefold` folder (ext4, f2fs, tmpfs) | Caseless, ignoring Unicode normalization |
| vfat, exFAT, SMB/CIFS | Caseless |
| Others, FUSE included | Case-sensitive |

Erring towards caseless only numbers one item too many.

## Remaining gap

ntfs3 with `nocase` and lowntfs-3g with `ignore_case` are treated as case-sensitive: the copy fails, without loss.

## Image tests and pitfalls

- `OXYDE_TEST_CASELESS=<mounts>`, `OXYDE_TEST_CASEFOLD=<+F folder>:<ordinary folder>`.
- A casefold image: `mkfs.ext4 -O casefold -E root_owner=$(id -u):$(id -g)`, then `chattr +F` on an empty folder.
- vfat mounted by UDisks (`utf8`) also ignores the case of accented letters.
- `FS_IOC_GETFLAGS` refuses an `O_PATH` descriptor: reopen `.` for reading to read the `casefold` flag.
