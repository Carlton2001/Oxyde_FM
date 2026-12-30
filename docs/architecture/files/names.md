# Linux names and paths

In shared code on Linux, `/` is the only separator, `\` is an ordinary character, and names differing only by case are two items, except on filesystems ignoring case. Windows rules are grouped under `cfg(windows)`.

## Rules

- **Separator**: `std::path::is_separator` for every native path: a folder `a\b` is one breadcrumb step, tab title and completion step.
- **Comparison**: byte for byte outside Windows (`paths_match`).
- **New archive name**: empty, `.`, `..` and `/` are refused, as in Nautilus.
- **Case-only rename** on a caseless system: refused, as in Nautilus; no two-step rename.
- **Copies to a phone**: characters Android refuses become `_` ([phones](../system/volumes.md#phones-and-cameras-through-gvfs)). So do those [Windows refuses](#names-windows-refuses) on its volumes.
- **Archives**: internal `\` is read as `/` and Windows-incompatible names are refused. Changing this needs Windows tests.

## Names Windows refuses

A copy or a move to FAT, exFAT, NTFS or a Windows share gives `a:b` the name `a_b`, without a question, as Nautilus does ([`linux_refused_names.rs`](../../../crates/oxyde-platform-linux/src/platform/linux_refused_names.rs), through `Platform::accepted_file_name` and `transfer_naming::target_in`).

- Each of `< > : " \ | ? *` and each control character becomes `_`, so does a dot at the end; spaces at the end go. Folders included, at any depth.
- The new name is the item's own from then on: a taken one is asked about as any conflict, two items that get the same one are [numbered](#free-names), folders included (`a:b` and `a?b` give `a_b` and `a_b (2)`), and Undo gives the first name back.
- FAT and exFAT always refuse these names, or change them silently (a dot at the end). NTFS and shares depend on their options (`windows_names`, `mapposix`) and their server: a trial file, removed at once, tells whether the folder takes these characters (`tried`), once per volume for 30 s. A volume that takes them keeps the names.
- A trial stopped by a missing right or a full volume tells nothing: the next name tries again.
- Unchanged: a rename typed by the user, an extraction, names reserved by Windows (`CON`), and other causes, which are [asked about](operations.md#items-that-fail).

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

- `OXYDE_TEST_WINDOWS_NAMES=<mounts>`: FAT, exFAT, or ntfs-3g with `windows_names` on a block device.
- `OXYDE_TEST_CASELESS=<mounts>`, `OXYDE_TEST_CASEFOLD=<+F folder>:<ordinary folder>`.
- A casefold image: `mkfs.ext4 -O casefold -E root_owner=$(id -u):$(id -g)`, then `chattr +F` on an empty folder.
- vfat mounted by UDisks (`utf8`) also ignores the case of accented letters.
- `FS_IOC_GETFLAGS` refuses an `O_PATH` descriptor: reopen `.` for reading to read the `casefold` flag.
