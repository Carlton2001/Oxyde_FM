# Format window (Windows)

Formats removable drives. Code: `commands/volume_format` in `oxyde-platform-api` (plan), `windows_format/` (probe and writing), `systems/file_ops/format.rs` (operation).

## Plan

Pure and tested (`volume_format.rs`): usage presets (Universal → exFAT, Devices → FAT32, Windows → NTFS, Custom), allowed file systems and cluster sizes, label checks, `FormatRequest`, and `FormatFailure` (busy, write protected, no media, access denied, replaced, size, label, capacity).

## Window

- Fields, a disk drawing and a warning; explanations sit in lists and tooltips. A partition reset's button carries a shield.
- The keyboard starts on the usage; only the Format button formats, Enter elsewhere does not. Changing the partitions or any field during the check for holders asks again.
- The window closes when its drive leaves, even for a moment.
- The drawing shows the disk's partitions (`IOCTL_DISK_GET_DRIVE_LAYOUT_EX`, no elevation); what will be erased is tinted.

## Writing

- The probe's identity is checked again before writing: same disk number and identifier, size and volume serial number, then the first three once more before `FormatEx` opens the volume by name. A serial number or disk identifier missing on either side is unknown, not a refusal.
- **Lock**: `FSCTL_LOCK_VOLUME`, 10 retries of 200 ms. `holders.rs` names the holders from the handle table; "Format anyway" dismounts and locks a new handle.
- FAT32 above 32 GB is written by `volume_format/fat32.rs`; everything else by `FormatEx` (`fmifs.rs`), with a root without final backslash.
- Unbuffered write-through access (`raw.rs`, `sectors.rs`).

## Capacity check

Optional: 64 KiB stamped blocks written at about 24 positions, then read back, detect fake drives (`capacity.rs`). Few positions, as each write on a USB stick is slow.

## Whole-disk reset

For a removable, non-system disk; needs an administrator.

1. `oxyde.exe --format-disk` starts elevated (`elevated.rs`), with two pipes for progress and cancel.
2. The helper (`disk.rs`) rechecks the disk (size, MBR signature or GPT identifier, the volume shown still on it with its serial number), locks and dismounts all volumes, rechecks, wipes the first and last MiB, writes an MBR or GPT single partition.
3. It waits for the volume and formats it.

## Operation

It appears in Operations (verify, then format). Watchers under the erased volumes are released first, then reconciled (`format_ended`).
