# Volumes

Drives and partitions: listing, mount, unmount, eject, images. On Linux they behave as in Nautilus. Network drives are covered in [network](network.md); formatting on Windows in [format window](format.md).

## Interface

`Platform::volumes` returns a `Volumes` (`crates/oxyde-platform-api/src/platform/volumes.rs`), implemented by `windows_volumes.rs` and `linux_volumes.rs`. Default methods let Linux add capabilities without Windows code.

| Group | Methods |
| --- | --- |
| Listing | `list`, `roots`, `mount_points`, `unmounted`, `watch`, `polls`, `write_protection` |
| Actions | `actions`, `mount`, `unmount`, `eject`, `format`, `format_target`, `format_users`, `format_volume` |
| Hardware | `is_ssd`, `is_internal_ssd`, `physical_disk_id` |
| Images | `mounted_disk_images`, `mount_disk_image`, `unmount_disk_image` |

- A `DriveInfo` is identified by path; `file_system`, `device` and the disk model show in Properties.
- `volume_id` is the filesystem UUID (`None` on Windows, network mounts, without UDisks2).
- `UnmountedVolume` is a separate list (empty on Windows); `as_drive()` gives it actions and Properties.
- `VolumeError`: `Cancelled` (no message), `NotAuthorized`, `Busy`, `WindowsHibernated`, `Other`.

`actions` is pure:

| Platform | Eject | Unmount | Format |
| --- | --- | --- | --- |
| Windows | USB | Never | Local fixed or removable drive with its own letter; SUBST refused |
| Linux | Removable or optical | Other volumes | Volume with a device, if GNOME Disks is there |

Linux offers nothing for `/`, network mounts (except GVfs unmount) or without UDisks2.

## Linux

Code: `crates/oxyde-platform-linux/src/platform/linux_volumes/`.

| Module | Role |
| --- | --- |
| `udisks.rs` | `zbus` client of UDisks2 |
| `inventory.rs` | Pure mapping to `DriveInfo`, tested on fixtures |
| `actions.rs` | Unmount and eject, polkit dialogs |
| `format.rs` | Opens GNOME Disks |
| `holders.rs` | Names processes holding a busy volume |
| `watch.rs`, `signals.rs` | Mount table and UDisks2 signals |
| `disks.rs` | Physical disk of a path |
| `images.rs` | ISO and IMG mounting |
| `fallback.rs` | `mountinfo` without UDisks2 (WSL, containers): no mount or eject |

### Inventory

- Shown as GVfs does: under `/run/media/$USER/`, `/media/` or home without hidden component; `/etc/fstab` `x-gvfs-show` and `x-gvfs-hide` apply; `HintIgnore` hides EFI, recovery and swap.
- Order: `/` ("Root"), internal, removable, optical, each naturally sorted. `HintSystem` is not used, as UDisks2 sets it on every internal disk.
- Media types: CD/DVD, image, SSD, HDD, USB-SSD or USB. LUKS and LVM volumes have none.
- Unmounted: filesystems without mount point; a partitioned disk gives way to its partitions.

### Actions and refresh

- Unmount and eject block a background thread until polkit answers. Eject unmounts every partition, then ejects or powers off.
- Format calls GNOME Disks as Nautilus does; Disks confirms and formats.
- `watch.rs` polls `POLLPRI` on `/proc/self/mountinfo`, so polling drops from 2 s to a 30 s fallback. `signals.rs` covers unmounted volumes plugged in.
- `disks.rs` answers are cached 10 s; network shares are marked by the top bit; unknown is 0. USB sticks declare themselves rotational and stay cautious.

### Disk images

The image is opened and passed to `LoopSetup` read-only, filesystems mounted under `/run/media/$USER`, then `SetAutoclear` detaches after the last unmount. Only images the reader cannot decode (UDF, FAT) are mounted on opening; VHD and VHDX are Windows only.

## Windows

`WindowsVolumes` follows Explorer. A removable drive opens Oxyde's [Format window](format.md); a fixed one opens Disk Management. On an ejection veto, `windows_eject_holders.rs` reads Kernel-PnP event 225, the only place Windows names the processes.

## Display

- Linux names a drive by its label ("Root", "Data"); unlabeled ones "487 GB Volume". Windows keeps "Name (C:)".
- **Rename** keeps a name in Oxyde only, by UUID (`volumes.json`, `app/volume_names.rs`), kept by a reset. Nothing is written to the disk; a reformat loses it. Mounted volumes only.
- Unmounted volumes are dimmed under Drives. A click mounts and opens; the menu offers Open, Open in new tab, Mount, Format…, Properties.
- Menu: Unmount, Eject, Format… (`app/drive_format.rs`). `release_drive` drops watchers first, or Linux answers Busy.
- "System properties" exists only on Windows.

## WSL and other servers (Windows)

- A Linux sidebar row lists distributions from the `Lxss` registry. Reaching `\\wsl.localhost\<name>` starts a distribution, so nothing touches it before a user action.
- `\\server` shares come from WNet, uncancellable: the tab gives up after 30 s (`listing_limit`).
- Expand all skips `/proc`, `/sys`, `/dev`, `/run`, network, FUSE and 9p mounts, and file systems already seen higher up.

Pitfalls: a GPUI row cannot read the application during render; Nautilus keeps folders open when another program unmounts.
