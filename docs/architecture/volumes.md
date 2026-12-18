# Volumes

Volumes live in a domain trait rather than `Platform`, and on Linux match Nautilus: mounted and unmounted partitions, mount on click, unmount and eject with authentication, refresh by signals. Network drives (`map_network_drive`, `is_network_path`…), `install_disk_image_autoplay_handler` (window integration, stays in `Platform`) and per-drive trash policy are separate.

## Interface

`Platform` exposes `fn volumes(&self) -> &dyn Volumes`, defined in `src/platform/volumes.rs`, implemented by `windows_volumes.rs` and `linux_volumes.rs`:

```rust
pub trait Volumes: Send + Sync {
    fn list(&self, skip_hardware_info: bool) -> Vec<DriveInfo>;
    fn roots(&self) -> Vec<DriveInfo> { self.list(true) }
    fn mount_points(&self) -> Vec<String> { Vec::new() }
    fn watch(&self, revision: Arc<AtomicU64>) -> Result<Option<Box<dyn Send>>, String>;
    fn unmounted(&self) -> Vec<UnmountedVolume> { Vec::new() }
    fn actions(&self, drive: &DriveInfo) -> DriveActions;         // pure, no system call
    fn mount(&self, id: &str) -> Result<String, VolumeError>;     // mounted path
    fn unmount(&self, path: &str) -> Result<(), VolumeError>;
    fn eject(&self, path: &str) -> Result<(), VolumeError>;
    fn format(&self, drive: &DriveInfo, owner: Option<u64>) -> Result<(), VolumeError>; // system dialog
    fn is_ssd(&self, path: &Path) -> bool;
    fn physical_disk_id(&self, path: &Path) -> u64;
    // + the three disk image methods
}
```

- `DriveInfo` is identified by its path. Properties show its `device` and its disk (`format::disk_description`: model, then « Disk #1 » on Windows, `/dev/nvme1n1` on Linux); the duplicate search badges its media and disk (`nvme1n1` on Linux). Windows reads the model from `StorageDeviceProperty`. `file_system` gives the format shown in Properties (NTFS, FAT32, exFAT, ext4…): `GetVolumeInformationW` on Windows, UDisks2 `IdType` and `IdVersion` on Linux, nothing for a FUSE mount.
- `actions(drive) -> DriveActions { unmount, eject, format }` decides the menu from the listed drive. The default, Windows's, gives `eject = is_usb()`, `unmount = false` and `format = false`. Linux follows the GTK sidebar: a removable or optical drive ejects, another volume unmounts; neither `/`, network mounts nor the fallback without UDisks2 offer an action. `format` follows Nautilus: a volume with a device, when GNOME Disks is there.
- `DriveInfo::volume_id` and `UnmountedVolume::volume_id` carry the filesystem UUID (UDisks2 `IdUUID`), which names the volume across mounts; `None` on Windows, for network mounts and without UDisks2.
- `UnmountedVolume { id, label, size, removable, file_system, volume_id, device, disk_model, media_type, physical_id }` is a separate list in state (`unmounted_volumes`); Windows returns it empty. On Linux `id` is the UDisks2 block object; `mount` refuses any other D-Bus path. `as_drive()` gives the `DriveInfo` it would have mounted, with an empty path and no measured space: `actions` and `format` take it (only `format` applies), and so do its Properties.
- `VolumeError` distinguishes `Cancelled` (authentication canceled: no message), `NotAuthorized`, `Busy(applications)` (open files), `WindowsHibernated` and `Other(detail)`.

Default trait methods let Linux add capabilities with no Windows code.

## Linux: `src/platform/linux_volumes/`

- `udisks.rs`: `zbus::blocking` client to `org.freedesktop.UDisks2` (`GetManagedObjects`). `zbus` is the one GPUI's Linux backend already uses.
- `inventory.rs`: pure function from UDisks2 objects to `DriveInfo`, tested on fixtures, like GVfs. `HintIgnore` hides EFI, recovery and swap. A mounted volume appears under `/run/media/$USER/`, `/media/` or the home folder, with no hidden component; mounted at its `/etc/fstab` mount point, the entry's options come first, as in GVfs: `x-gvfs-show` shows it anywhere, `/mnt` included, and `x-gvfs-hide` hides it. `/` comes first ("Root"), then internal disks, removable, optical, each by name (natural sort); unmounted volumes follow the same order. `HintSystem` is not used: UDisks2 sets it on every internal disk, `Data` included. Optical → `cdrom`, removable or USB → `removable`. Capacity through `rustix::fs::statvfs` in detailed mode, except network mounts. Hardware as Windows gives it: `device` is the block's `PreferredDevice` (`/dev/nvme1n1p3`), `physical_id` the device of its partition table's block, or its own for a filesystem filling a disk or a loop device (`/dev/nvme1n1`), `disk_model` the drive's `Vendor` and `Model`, `media_type` from `Drive.Optical`, `ConnectionBus` and `RotationRate`: CD/DVD, IMAGE for a loop device, SSD or HDD, USB-SSD, or USB alone, since USB keys tell the kernel they rotate. LUKS and LVM volumes, whose block has no drive, keep none.
- `inventory::unmounted`: filesystems (`IdUsage = filesystem`) with no mount point, like GVfs's volume monitor. `HintIgnore` hides them, a whole partitioned disk gives way to its partitions, an `/etc/fstab` entry outside user locations stays hidden except with `x-gvfs-show`, which takes precedence over `x-gvfs-hide`, as in GVfs. `Filesystem.Mount` with no option returns the mount point; ntfs-3g reports a hibernated or fast-started Windows (`WindowsHibernated`).
- `actions.rs`: `Filesystem.Unmount` with empty options, so `auth.no_user_interaction = false`: polkit has GNOME show its dialog if needed, and the call blocks the background thread until answered. Eject unmounts all the disk's mounted partitions, then `Drive.Eject` for optical media, otherwise `Drive.PowerOff` when possible (safe removal, as on Windows), else `Drive.Eject`. UDisks2 errors map `NotAuthorizedDismissed` → `Cancelled`, `NotAuthorized*` → `NotAuthorized`, `DeviceBusy` → `Busy`.
- `format.rs`: "Format…" as in Nautilus, which offers it for a volume with a Unix device when the session bus can activate `org.gnome.DiskUtility` (GNOME Disks, Flatpak included). `probe` asks `ListActivatableNames` once, on the first listing's background thread, and `actions` reads the answer. `format` calls `org.gtk.Application.CommandLine` on `/org/gnome/DiskUtility` with Nautilus's arguments (`options`: `block-device`, `format-device`), as `gnome-disks --block-device <device> --format-device`: Disks confirms, unmounts the volume and formats it, and the surveys see the result. The call returns once Disks has taken the request; a failure shows `drive-format-failed`.
- `holders.rs`: on `Busy`, like GNOME's "Volume busy" dialog, walks `/proc` (working directory, root, executable, descriptors, mappings) and names the user's processes holding the volume; the message adds "Open in: nautilus." Nautilus is only told of unmounts started by GNOME; otherwise it keeps its folders open.
- `watch.rs`: a thread `poll`s the `POLLPRI` flag the kernel raises on `/proc/self/mountinfo` at each mount or unmount in the namespace, from UDisks2, `mount` or a network client, bumping the revision. The list refreshes at once; polling goes from 2 s to 30 s as a fallback only. Closing the guard's pipe ends the thread. Works without UDisks2.
- `signals.rs`: UDisks2 `InterfacesAdded`/`InterfacesRemoved` and `PropertiesChanged` on `Filesystem` or `Block` bump the same revision, covering volumes plugged in but unmounted, and state UDisks2 records after the kernel. Job progress and SMART measures are ignored. The thread has its own connection; a blocking iterator does not wake, so it stops at the signal after the guard is released.
- `disks.rs`: physical disk of a path, for the pace of copies, searches and duplicates. The deepest mount containing the path gives its `/dev/…` source; `/sys/dev/block/MAJ:MIN` leads to the partition, its parent to the disk, and a device mapper volume (LUKS, LVM) to its first underlying device. Id `(major << 20 | minor) + 1`, `queue/rotational = 0` for SSD, host hash with the top bit for a network share, 0 if unknown (tmpfs, overlay). Answers are kept 10 s per filesystem (`st_dev`). USB sticks declare themselves rotational, so they stay on the cautious path.
- `images.rs`: ISO and IMG images, as GNOME's Disk Image Mounter. The image is opened, then passed by descriptor to `Manager.LoopSetup` (`read-only`), which polkit allows the active session's user. UDisks2 probes in the background: once the device's filesystems, or its partitions' (`Partition.Table`), stop changing between two readings (5 s at most), each is mounted under `/run/media/$USER`, then `Loop.SetAutoclear` lets the kernel detach the device after the last unmount, from the image menu or the drive's own Unmount. An image without a filesystem is detached and opens nothing. `mounted_disk_images` reads `Loop.BackingFile`. VHD and VHDX stay Windows-only (`utils::disk_image::mountable`); ISO9660 images are still browsed without mounting, and only those the reader cannot decode (UDF, FAT IMG) are mounted on opening.
- `fallback.rs`: without UDisks2 (WSL, container), all non-virtual `mountinfo` mounts (`mounts.rs`, escapes decoded), with no mount or eject; with UDisks2 it only adds network mounts.
- GVfs shares: see [Linux network](linux-network.md).

## Windows

`WindowsVolumes` in `windows_volumes.rs` delegates to the existing code. As Explorer, `actions` offers `format` for a local fixed or removable drive with a letter of its own (not a share, a disc nor a folder mount point); `windows_format.rs` refuses a SUBST letter, which would erase the volume it maps, then calls `SHFormatDrive` over the main window, on a blocking thread whose call runs the dialog's own message loop until it closes. Windows itself refuses the system volume or one in use. On an ejection veto, `windows_eject_holders.rs` reads event 225 of `Microsoft-Windows-Kernel-PnP` in the System log, the only place Windows names processes, those of other sessions included, and returns `Busy(applications)`. It keeps the ejected node and request time, and retains `System` only if alone. With no readable event, the error stays `Other` with the PnP code.

## Interface

- Linux names a drive by its label alone ("Root", "Data"), like Nautilus and Dolphin, in the sidebar, tabs, properties and trash list (`format::drive_name`); the tooltip and Properties' Location give the mount point. The breadcrumb starts at a volume's mount under its name, as Nautilus's and as for GVfs shares (`top_bar::mount_root`, innermost mount but `/`); editing the path shows the mount folder. Without a label, a volume is called "487 GB Volume" from its partition size (`DriveInfo::volume_bytes`, key `unlabeled-volume`), rather than the UUID naming its mount folder; named volumes come first. Windows keeps "Name (C:)".
- Names of the user's: "Rename" in a drive's menu, when it has a `volume_id`, opens the rename dialog in volume mode (`app/volume_names.rs`, `OxydeApp::volume_rename`). The name is kept in Oxyde only, by UUID, in `volumes.json` beside `config.json` (`AppConfig::volume_names`), which a preferences reset keeps, like `themes.json`; the file exists once a volume is named. Nothing is written to the disk: other systems keep its label, and a reformatted volume, with a new UUID, loses the name. `format::drive_name` and the unmounted rows read the `VolumeNames` global before the label; an empty name, or the system's (`format::system_drive_name`, the field's placeholder), removes it. Sort order still follows the labels. An unmounted volume's menu has no Rename: a volume is named while mounted.
- "System properties" exists only on Windows.
- Unmounted volumes (`SidebarItem::Volume`, `sidebar/volume_row.rs`) sit in the drives section after mounted ones, with dimmed icon and label and a "format · size" tooltip. Left click mounts in the background (`mount_volume` with `AfterMount::Open`), then navigates to the path; the collapsed rail shows them too. Cursor unchanged. Their menu follows Nautilus's (`menus::volume_context_menu`): Open, Open in new tab and Mount (`plug`, `AfterMount::Stay`, no navigation), Format… when `actions(as_drive()).format`, then Properties, which Nautilus lacks: `open_volume_properties` opens the Properties window on `as_drive()` with `unmounted`, no file loaded (`general::render_unmounted`: name, format and disk badge, Capacity from the partition size, Location « Not mounted », Device, Disk).
- WSL distributions (Windows): a "Linux" row (`SidebarItem::Linux`, `box` icon) above Network, absent with no distribution. `wsl_distributions` reads the `Lxss` registry: reaching `\\wsl.localhost\<name>` starts the distribution, so neither list nor icon touch that share before a user action. `\\wsl.localhost` cannot be enumerated: `list_network_shares` answers from the registry and it is not watched. Another server's shares (`\\server`) come from WNet in one call that waits on the server and cannot be cancelled: the tab gives up after 30 s (`Platform::listing_limit`), as on a GVfs share, the call left behind. "Expand all" does not enter `/proc`, `/sys`, `/dev`, `/run`, nor network, FUSE or 9p mounts (WSL's drives under `/mnt` included), nor a mount that shows again a file system met higher up, judged by device (a bind mount such as WSL's `/mnt/wslg/distro`, which shows `/`): walking it would list the same tree twice and exhaust inotify. Each of them still opens on its own.
- Menu: "Unmount" (`eject` icon) if `actions.unmount`, "Eject" (`unplug`) if `actions.eject`, "Format…" (`paint-roller`) if `actions.format`, last before Properties in the renaming and deletion section (`OxydeApp::format_drive`, `app/drive_format.rs`). `release_drive` handles both: watches are released before the call, otherwise Linux answers `Busy`; a canceled authentication shows nothing.
- Keys `drive-unmount`, `drive-unmount-failed`, `drive-mount`, `drive-format`, `drive-format-failed`, `properties-not-mounted`, `drive-holders`, `drive-mount-failed`, `drive-mount-hibernated` and `volume-name-local` (the rename dialog's note) in all five catalogs.

## Decisions

- Partitions shown: those Nautilus shows, per UDisks2 hints, including Windows partitions not marked `HintSystem`.
- `/` is named "Root", as in Dolphin. Linux conventions take priority over Windows ones.

## Pitfalls

- A GPUI row cannot read the application during its render: state goes through the presentation.
- Nautilus keeps its folders open when another program unmounts.
