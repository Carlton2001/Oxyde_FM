# Volumes

Drives and partitions: listing, mount, unmount, eject, images. On Linux they behave as in Nautilus. Network drives are covered in [network](network.md); formatting on Windows in [format window](format.md).

## Interface

`Platform::volumes` returns a `Volumes` (`crates/oxyde-platform-api/src/platform/volumes.rs`), implemented by `windows_volumes.rs` and `linux_volumes.rs`. Default methods let Linux add capabilities without Windows code.

| Group | Methods |
| --- | --- |
| Listing | `list`, `roots`, `mount_points`, `unmounted`, `portable`, `watch`, `polls`, `write_protection` |
| Actions | `actions`, `mount`, `unlock`, `save_password`, `open_unlock_window`, `unmount`, `eject`, `format`, `format_target`, `format_users`, `format_volume` |
| Hardware | `is_ssd`, `is_internal_ssd`, `physical_disk_id` |
| [Free space](../files/operations.md#free-space) of a folder | `space`, `mounted_at`, and `occupied` for a file |
| Images | `mounted_disk_images`, `mount_disk_image`, `unmount_disk_image` |

- A `DriveInfo` is identified by path; `file_system`, `device` and the disk model show in Properties.
- `volume_id` is the filesystem UUID (`None` on Windows, network mounts, without UDisks2).
- `UnmountedVolume` is a separate list (empty on Windows); `as_drive()` gives it actions and Properties.
- `VolumeError`: `Cancelled` (no message), `NotAuthorized`, `Busy`, `WindowsHibernated`, `PasswordRequired`, `WrongPassword`, `NoFileSystem`, `Other`.
- `locked`, on both, tells an encrypted volume the system cannot read yet: a padlock in the sidebar. A `DriveInfo` is only locked on Windows, an `UnmountedVolume` only on Linux.

`actions` is pure:

| Platform | Eject | Unmount | Format |
| --- | --- | --- | --- |
| Windows | USB, CD and DVD | Never | Local fixed or removable drive with its own letter; SUBST refused |
| Linux | Removable or optical | Other volumes | Volume with a device, if GNOME Disks is there |

Linux offers nothing for `/`, network mounts (except GVfs unmount) or without UDisks2.

## Linux

Code: `crates/oxyde-platform-linux/src/platform/linux_volumes/`.

| Module | Role |
| --- | --- |
| `udisks.rs` | `zbus` client of UDisks2 |
| `inventory.rs` | Pure mapping to `DriveInfo`, tested on fixtures |
| `actions.rs` | Unlock, mount, unmount and eject, polkit dialogs |
| `layers.rs` | What an unlocked or LVM volume lies on |
| `space.rs` | Free space a transfer can rely on, by file system |
| `secrets.rs` | Passwords of encrypted volumes in the keyring |
| `format.rs` | Opens GNOME Disks |
| `holders.rs` | Names processes holding a busy volume |
| `watch.rs`, `signals.rs` | Mount table and UDisks2 signals |
| `disks.rs` | Physical disk of a path |
| `images.rs` | ISO and IMG mounting |
| `fallback.rs` | `mountinfo` without UDisks2 (WSL, containers): no mount or eject |

### Inventory

- Shown as GVfs does: under `/run/media/$USER/`, `/media/` or home without hidden component; `/etc/fstab` `x-gvfs-show` and `x-gvfs-hide` apply; `HintIgnore` hides EFI, recovery and swap.
- Order: `/` ("Root"), internal, removable, optical, each naturally sorted. `HintSystem` is not used, as UDisks2 sets it on every internal disk.
- Media types: CD/DVD, image, SSD, HDD, USB-SSD or USB. An unlocked or LVM volume has that of its disk, found under it (`/sys/dev/block/*/slaves`); over disks of different kinds, none.
- Unmounted: filesystems without mount point; a partitioned disk gives way to its partitions, and an encrypted volume to the unlocked one.

### Actions and refresh

- Unmount and eject block a background thread until polkit answers. Eject unmounts every partition, then ejects or powers off.
- Format calls GNOME Disks as Nautilus does; Disks confirms and formats.
- `watch.rs` polls `POLLPRI` on `/proc/self/mountinfo`, so polling drops from 2 s to a 30 s fallback. `signals.rs` covers unmounted volumes plugged in.
- `disks.rs` answers are cached 10 s; network shares are marked by the top bit; unknown is 0. USB sticks declare themselves rotational and stay cautious.

### Encrypted volumes

LUKS, BitLocker and VeraCrypt volumes that UDisks2 recognizes, as in Nautilus.

- A locked one is dimmed under Drives. A click, or Unlock in its menu, calls `mount`, which opens it with the password kept in the keyring, else gives `PasswordRequired` and what to ask. The window (`app/volume_password.rs`, sharing `app/password_prompt.rs` with archives) then calls `unlock`. A wrong password keeps it open.
- Passwords are kept as GVfs keeps them, by the UUID of the volume (`secrets.rs`, Secret Service): Nautilus and Oxyde find each other's. The window offers GTK's three durations, as for servers. One that no longer opens the volume is replaced, or deleted when the new one is not kept.
- A keyring without a collection for the session, which GNOME's has and KeePassXC's lacks, keeps nothing until logout: a warning says so (`VolumeError::NoSessionKeyring`).
- The keyring may ask for its own password first. Nothing is offered without a keyring, nor for a volume without a UUID, such as VeraCrypt's.
- VeraCrypt: UDisks2 looks for such volumes only when `/etc/udisks2/tcrypt.conf` exists (an empty file; restart `udisks2`). Without it neither Nautilus nor Oxyde lists them. It then lists as locked any disk filled with random data (`crypto_unknown`).
- For VeraCrypt, the window also asks the PIM and whether to open the hidden volume, as Nautilus does. A wrong password takes about 8 s to refuse, twice that for a hidden volume: every hash is tried.
- libblockdev only tells a wrong password by its text (`actions::refused_password`), and as an invalid argument for BitLocker.
- Unmounting locks it again, and ejecting locks every volume of the drive.
- Over LVM, as Ubuntu and older Fedora encrypt their disk, the largest logical volume is mounted and the others are listed, once the system has started them (5 s at most). Unmounting leaves the disk unlocked: stopping LVM is not Oxyde's to do.
- A Fedora whose `/etc/lvm/devices/system.devices` does not name the disk does not start them: the volume is locked again, with a message (`NoFileSystem`).
- Not offered: key files, and a Windows system disk encrypted by VeraCrypt.
- With a real encrypted disk: `tests/encrypted.rs`, and with a real keyring: `tests/secrets.rs`. Both are ignored by default, and their headers tell how to run them.

### Disk images

The image is opened and passed to `LoopSetup` read-only, filesystems mounted under `/run/media/$USER`, then `SetAutoclear` detaches after the last unmount. Only images the reader cannot decode (UDF, FAT) are mounted on opening; VHD and VHDX are Windows only.

### Phones and cameras through GVfs

As Nautilus, `linux_volumes/devices.rs` leaves them to GVfs, whose FUSE folder gives each file a path: previews, search, archives, choosers and other applications work there.

- The volume monitors of GVfs (`gvfs-mtp`, `gvfs-gphoto2`, `gvfs-afc`) list the devices plugged in, over the D-Bus interface GIO itself uses. Without them, or without `gvfs-fuse`, no phone shows.
- One not mounted is an `UnmountedVolume` (`portable`): dimmed, mounted by a click. GNOME mounts it by itself. Mounted, it is a drive of type `PORTABLE_DRIVE`, with Unmount.
- A phone that shares nothing, charging or locked, can only be told once mounted. It then stays dimmed, as if it was not, and a click says what to do (`VolumeError::SharesNothing`).
- An iPhone has two entries, as in Nautilus: its photos (PTP, `gvfs-gphoto2`) and the documents of its applications (`gvfs-afc`).
- GVfs asks for the storages of a camera once, when it is plugged in. An iPhone still locked, or that does not trust the computer yet, has none, and its photos would never show. `linux_volumes/apple.rs` finds it through udev and lists it under the URI GVfs would give it.
- GVfs also keeps the empty list of a camera mounted too early: a click on one found empty mounts it anew.
- A camera whose root refuses writes, as an iPhone's photos, is a read-only location ([rules](../interface/file-views.md#read-only-locations)); GVfs refuses their deletion too (`devices::protect`).
- An iPhone converts HEIC photos and HEVC videos while it gives them over PTP, and fills a photo with zeros up to the size of its original.
- That conversion fails at times, after 1 to 30 s (`EIO`): several videos and one photo of an iPhone XS Max (iOS 18.7), some of them at each attempt. Every converted video failed later in the same session.
- With Settings > Apps > Photos > Transfer to Mac or PC > Keep Originals, then a new plug-in, none of 378 files failed. Photos are then HEIC, which [Oxyde decodes](../content/previews.md#heic-photos).
- Oxyde can neither read nor change that setting, but a HEIC photo tells the originals: an iPhone that converts names them `.JPG`. Its latest folders are looked at once it is mounted (`linux_volumes/apple.rs`, `windows_portable/originals.rs`, `utils::device_media`), 0.35 s here. Until then, or without any HEIC photo, it is taken as converting, and all its videos [wait for Play](../content/viewer.md#files-of-a-phone).
- Windows 11 gets the originals even from an iPhone set to Automatic (iOS 18.7): 102 files that Linux partly received as JPG, 20 of them failing, came whole.
- An iPhone takes the standard `GetPartialObject` (0x101B): 33 MB/s, 4 MiB in 0.15 s, the same bytes as whole. GVfs does not use it. Through the driver of Windows, only a part at the start of the file is right: asked for one further on, the iPhone sends the file from its start.
- When a photo or a video fails to open or to be copied, `Platform::converts_media` recognizes the device and the interface gives this advice. A copy [goes on without it](../files/operations.md#per-item-results).
- macOS asks for the originals itself (`ICCameraDevice.mediaPresentation`), by a command that is not documented. Apple's other access (`afc://<serial>/`) gives them whatever the setting, but shows the storage of the phone rather than its library: edited and imported photos are elsewhere, others appear that the library does not list, and files can be written.
- MTP serves one program at a time, and GVfs only says that the device did not open: `devices::mount_held` names the programs that have its `/dev/bus/usb` file open (`VolumeError::Busy`).
- Fedora KDE and Kubuntu do not install GVfs: phones show once it is there. KDE's own bridge, `kio-fuse`, refuses `mtp:`.
- KDE's `kiod6` opens a phone for Dolphin and keeps it, even with Dolphin closed. On a click, `linux_volumes/kiod.rs` asks it to quit, as `kquitapp6` does, when no MTP worker runs (no program uses the phone) and when it watches no file for another program. KDE starts it again when needed. Nothing happens without a click.
- While Oxyde has the phone, Dolphin finds none, until it is unmounted or plugged in again.
- `Platform::lists_file_by_file` spares it what reads folders ahead: arrows of the tree are presumed, Expand all is not offered.
- Copies follow the rules of a [network share](network.md). MTP takes no date: files bear that of the copy (`utils::file_dates`). Deletion is permanent.
- A file being written has the size of an empty one until its writer closes it. The kernel keeps that size for a second when the folder is listed meanwhile, by a tab or another program: `linux_gio::ask_size` asks for it again before a copy is read back, always through a new handle.
- Android refuses `< > : " \ | ? *` and control characters in the name of a file, and any file in a folder of such a name, with a mere `EIO`. A copy puts `_` in their place (`Platform::replacement_file_name`), as does the search for conflicts.
- Two such names becoming the same stop the copy before it writes anything. A folder can take such a name, which would then hold no file: renaming one so is refused.
- The first listing of a folder asks the phone about each file: 10 to 50 ms each on a Pixel 7 (23 s for 436 photos), then nothing until it is unmounted. It has no time limit, unlike that of a network share.
- Up to 64 MiB, a file goes to a phone and comes back in one piece, by GIO's own copy as with Nautilus (`linux_gio/whole_files.rs`), rather than in parts through FUSE. On a Pixel 7, photos of 3 MB go at 2.8 a second instead of 1.9, read back and compared, and come at 8.3 instead of 5.7.
- The phone keeps nothing of a file in one piece that is interrupted. Stopping an operation waits for its end, two seconds at most: a Pixel 7 no longer answers after some cancelled transfers, until it is plugged in again. A larger file goes by parts, which can stop anywhere.
- Parts can only be written with the Android extensions of MTP. Other devices take files of any size in one piece, which stopping then cancels.
- Before GVfs 1.58 (Ubuntu 24.04, Linux Mint 22, Debian 13), its folder only moves items: a new name fails with `EIO` in the same folder, after the file it was to replace is gone, and is silently forgotten in another one.
- `linux_rename::named` then asks GVfs itself (`linux_gio/phone_names.rs`), as Nemo does. The kernel takes the renamed item for another object: `Platform::reopened_item` gives the history its new proof.
- A removal also goes straight to GVfs: FUSE first renames a file still open, which the same versions refuse.
- GVfs 1.62 keeps the old name of a moved file until its folder is listed again, and answers `EIO` for it. The interface lists after each operation.
- With an iPhone: the ignored tests `iphone` and `kept_thumbnails` of `oxyde-platform-linux`, which only read.
- With a phone plugged in: `cargo test -p oxyde-platform-linux --lib devices::tests::a_phone -- --ignored --nocapture`, and `phone_folder` in `oxyde-fs`, which writes in the folder `OXYDE_PHONE_FOLDER` names.

## Windows

`WindowsVolumes` follows Explorer. A removable drive opens Oxyde's [Format window](format.md); a fixed one opens Disk Management. On an ejection veto, `windows_eject_holders.rs` reads Kernel-PnP event 225, the only place Windows names the processes.

Drives are read again when a device interface comes or goes, and when a disc does, which Windows only tells windows about (`windows_drives/discs.rs`); every 30 s otherwise, or 5 min while no window can be seen (`main_windows/presence.rs`).

The servers of mapped drives are asked apart, 2.5 s at most (`windows_drives/shares.rs`): one that does not answer keeps its last details and holds back no other drive. The question about its Recycle Bin is never asked of a share, which has none (`windows_recycle_bin.rs`): resolving its volume would wait for the server too. An empty CD drive shows as "CD/DVD Drive".

### BitLocker

- A locked drive keeps its letter, and every access to its files fails with `FVE_E_LOCKED_VOLUME` (0x80310000). `list_drives` reads it from `GetVolumeInformationW`, and a listing gives `CommandError::VolumeLocked`: the tab says so and offers Unlock, as does the menu of the drive. A path on it given at launch opens its root.
- Unlock opens Explorer's own window, `bdeunlock.exe` (`windows_bitlocker.rs`). Unlocking through the API needs an administrator, and that window also takes the recovery key.
- Windows closes that window when another one is clicked. Oxyde waits for it to close or for the drive to open, then lists the drive again.
- Windows announces no unlocking made elsewhere. Locked drives are looked at again when the user comes back to Oxyde, and when a listing contradicts the last survey (`check_drive_lock`).
- Not offered: locking a drive, which needs an administrator too.

### Phones and cameras

They have no drive letter: `windows_portable.rs` reads them through Windows Portable Devices (WPD), as Explorer.

- `Volumes::portable` lists them apart from the drives (`Places::portable_devices`); USB sticks, which WPD lists too, are left out. The `GUID_DEVINTERFACE_WPD` notification refreshes the list.
- A device that shares no storage is an `UnmountedVolume` (`Volumes::unmounted`): dimmed, and a click says to unlock it and allow the transfer. Windows does not tell a phone that only charges from a locked one. It takes its place by itself once it shares its files.
- An iPhone asks at each plug-in whether to give access to its photos. Until then, or while it is locked, its storage shows empty: it counts as shared by none (`worker::storages`). The driver tells when the storage fills up (`windows_portable/events.rs`).
- A storage that takes no file, as an iPhone's, is a read-only location ([rules](../interface/file-views.md#read-only-locations)), where Delete stays if the device allows it (`WriteProtection::deletable`). The storage's access and the commands of the driver decide (`Session::takes`).
- Photos, videos, songs and PDFs show a thumbnail in the grid and a preview when hovered ([previews](../content/previews.md#phones-and-cameras)).
- A folder is `mtp://<device>/<storage>/<folder>`, in the names shown, unescaped. `Platform::is_portable_path` recognizes it, `list_portable` lists it and `portable_session` transfers its files. `utils::portable_path` (`oxyde-core`) composes and compares these paths. The device itself holds storages only: no file operation there (`paths::is_network_place`).
- `session.rs` keeps open devices on one thread, 30 s after the last request: object identifiers hold only while the device stays open. A failure opens it afresh.
- Files are read part by part with Android's `GetPartialObject64`, through the MTP extensions of the driver (`windows_portable/mtp.rs`, `parts.rs`): 4 MiB for the interface, whose other requests pass between two parts, 16 MiB for operations.
- The driver keeps the size it first saw of a file, even of a video still being filmed. Operations ask the phone for the current one before reading parts, and leave out a file that ends before it: a move would remove it (`contents::whole`).
- A stream of the driver asks for the whole file, and giving one up cancels the transfer: after about ten, a Pixel 7 gives no file any more, to Explorer either, until it is plugged in again (error 321). Parts take that the device is open for writing.
- Devices without that request, as an iPhone or a camera, are read in one transfer. The interface never cancels that of a camera, and reads at most 64 MiB that way.
- An iPhone bears it: after a hundred transfers cancelled in a row, each stopped in 30 ms, it gives its files as before. What the Viewer reads past 4 MiB takes a session of its own, which can stop anywhere (`stream_apart`).
- During a transfer, an iPhone refuses other files at once (`ResourceBusy`): they are asked for again every 20 ms (`contents::in_turn`). Folders already listed since it was plugged in still open.
- The first listing costs about 6 ms per file (436 photos: 2.8 s on a Pixel 7), later ones 0.2 ms while the device stays open.
- The answers of an iPhone must stay in order: see [below](#an-iphone-kept-waiting).
- Nothing reports changes on a phone: F5, folding and unfolding, or the end of an operation reads again.
- Not offered: search, duplicates, archives, batch rename, properties, « Open with », the Windows menu, favorites, copying an image and folder sizes, which need a system path (`FileEntry::has_system_path`). File choosers leave phones out.

#### An iPhone kept waiting

An iPhone breaks a transfer nobody reads for five seconds. From then on, through the driver of Windows, each request gets the answer to the one before, in every program: a photo comes whole, with the name asked for and the content of another. Comparing the copy with what was read shows nothing.

Cancelling, closing the device or its MTP session, and waiting a minute do not put it right; plugging it in again does (iPhone XS Max, iOS 18.7).

- Oxyde never keeps it waiting. A pause gives up the transfer. When a destination keeps a piece for 3 s, what follows is read and dropped, and the file is asked for again (`windows_portable/patience.rs`), three times at most before it is left out.
- Another program may still do it. When it opens an iPhone, Oxyde asks for its storages and its description in turn, 5 ms, and refuses it when the answers are not those (`Session::in_step`). It asks again when a file does not have the size announced, or a transfer fails.
- An iPhone refused so is dimmed, and an operation ends as if it was unplugged: the files left are asked for again once it is plugged in.
- The ignored tests of `windows_portable/tests/iphone.rs` only read.

#### Operations on a phone

The engine handles them in `systems/file_ops/portable.rs` (`oxyde-fs`), with the queue, progress, conflicts and cancellation of any [operation](../files/operations.md).

- One request at a time: a listing waits for the end of the part being transferred, or of the file without parts.
- Every copy is read back and compared; a move removes its source only after that. A file the device does not give is [left out and named](../files/operations.md#per-item-results). A file replaced on the phone keeps its content until the new one, written beside it, is compared.
- Names Windows refuses are adapted on the computer (`names::local`). Links, and direct transfers between an archive and a phone, are refused before any write.
- Deletion is permanent: the protocol has no trash. Items are removed one by one, the content of a folder first.
- On Android, deletions go straight to the phone (`DeleteObject`, `windows_portable/mtp.rs`), not through the driver's `Delete`. The driver tells its other clients of that one; Explorer then asks it where the deleted object is, and it reads the whole phone to find out, answering nobody meanwhile: ten minutes on a Pixel 7. A deletion made in Explorer still causes it.
- The driver goes on listing what was deleted that way: Oxyde asks the phone what is left (`Session::present`), Explorer shows those items until the phone is plugged in again.
- Android deletes a folder with all it holds: the phone must first say it is empty, or the folder stays (`DirectoryNotEmpty`).
- [Undo](../files/undo.md#reach-of-an-entry) removes a copy received from a phone; it stops at what a transfer changed on one.
- A pause between two parts keeps the place reached. In a file given whole, it gives up the transfer, and the file is read again from its start (`Run::read`): the device answers the interface meanwhile.
- Opening a file copies it first (`commands/portable.rs`, `app/portable_files.rs`): applications need a path. The copy is read-only, as changes would not reach the phone. Copies go after 7 days, or past 2 GiB.
- With a phone plugged in: `cargo test -p oxyde-platform-windows --lib windows_portable -- --ignored --nocapture --test-threads=1`. The write tests use a folder of their own in `Download`.

## Display

- Linux names a drive by its label ("Root", "Data"); unlabeled ones "487 GB Volume". Windows keeps "Name (C:)".
- **Rename** keeps a name in Oxyde only, by UUID (`volumes.json`, `app/volume_names.rs`), kept by a reset. Nothing is written to the disk; a reformat loses it. Mounted volumes only.
- Unmounted volumes are dimmed under Drives. A click mounts and opens; the menu offers Open, Open in new tab, Mount (Unlock when encrypted), Format…, Properties.
- Menu: Unmount, Eject, Format… (`app/drive_format.rs`). `release_drive` first drops the watchers and stops the searches and measurements on the drive, then waits up to 15 s for their end and for the watches still being set up (`drive_watchers/traversals.rs`), or the system answers Busy.
- "System properties" exists only on Windows.

## WSL and other servers (Windows)

- A Linux sidebar row lists distributions from the `Lxss` registry. Reaching `\\wsl.localhost\<name>` starts a distribution, so nothing touches it before a user action.
- The share of a distribution gives as creation date the older of the access and write dates: identities leave it out (`on_wsl`). It answers for the parent folder when asked about a folder through the handle that made it, until the folder is opened again.
- `\\server` shares come from WNet, uncancellable: the tab gives up after 30 s (`listing_limit`).
- A server or share that refuses the session asks to [sign in](network.md#windows-sign-in).
- Expand all skips `/proc`, `/sys`, `/dev`, `/run`, network, FUSE and 9p mounts, and file systems already seen higher up.

Pitfalls: a GPUI row cannot read the application during render; Nautilus keeps folders open when another program unmounts.
