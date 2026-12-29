# Continuing as administrator

New folder, New file and Rename, with their Undo and Redo, in a folder the user's rights do not reach. Copies, moves, deletions, extraction and batch rename do not ask yet: their actions stay [hidden there](../interface/file-views.md#read-only-locations).

## Sequence

1. The action runs with the user's rights. Only a refusal about rights goes further (`errors::rights_refused`), and only if an administrator could do it (`Platform::administrator_reach`).
2. The proofs are checked and a taken name is told, before any question (`administered::renamable`, `replayable`).
3. Oxyde asks in the window of the action (`components/administrator_dialog.rs`, `app/administered.rs`), then the system asks in its own way (`Platform::administrator`).
4. The change is made, its result checked with the user's rights, and the history records it ([`administered.rs`](../../../crates/oxyde-fs/src/commands/administered.rs)).

- Declined, nothing was done: a name being typed stays in its field. Clicking elsewhere then abandons it instead of asking again.
- The first name of an item just created uses the agreement of its creation (`NamingAgreement`): in the same window, within two minutes. Any other change asks again.
- One question shows at a time, each over its own window. A question about Undo or Redo holds the history until it is answered.
- An elevated side silent for a minute is given up, and a system prompt after five: the history is free again, and Oxyde says that the folder must be checked, as the change may have been made.
- File choosers never ask: they belong to another application. Nor does a rename inside an archive, whose file is written anew.

## The elevated side

It only creates, renames and removes (`Administrator`): Oxyde never runs as administrator and is given nothing read with those rights. See its [limits](../../security/status.md#changes-as-administrator).

| | Windows | Linux |
| --- | --- | --- |
| Means | `IFileOperation` created through the elevation moniker, held by one thread | GVfs `admin://`, through GIO |
| Question | UAC, over the window; for an administrator it names Oxyde, for another user « File operation, Microsoft Windows » | polkit's agent; the system remembers the answer for a few minutes |
| Not offered | Shares, read-only volumes, Oxyde already elevated, and a folder the user could make a link | The same, GVfs without `admin://`, removable media, and a folder with a parent the user can change |
| Declined | Silent | Said: GVfs answers the same for a prompt dismissed, a refusal and a session without an agent |
| New items | Owned by the administrators, with the folder's inherited rights | Owned by root |

- Windows numbers a name taken meanwhile: the change is taken back and the name reported as taken.
- On Linux, GVfs also answers the same for polkit and for root's own refusal: a harmless read comes before each change to tell them apart.
- A template is made in a temporary folder with the user's rights, then copied. Windows' elevated side reads it by its path: every file given to it goes through `HeldSource`, which keeps another from taking its place.

## Tests

- `administered/tests/replay.rs`: a folder closed to the user, opened by a stand-in administrator.
- Windows: the same `IFileOperation`, not elevated. The real prompt needs Windows Sandbox or a virtual machine.
- Linux: `gvfs_creates_renames_and_removes_as_root` is ignored; it needs a root folder in `OXYDE_ADMIN_TEST_FOLDER` and a polkit rule that agrees.
