# Linux network (SMB and GVfs)

As Nautilus, Oxyde asks GIO to mount a location through GVfs, then browses its local FUSE path with ordinary file operations. Windows maps network drives its own way.

## Layers

| Code | Role |
| --- | --- |
| `platform/remote.rs` (`oxyde-platform-api`) | `RemotePrompt`, `RemoteAnswer`, `RemoteLocation`, `RemoteError`; Windows keeps the defaults |
| `linux_gio.rs` | GIO loaded at runtime; without GLib only the network is missing |
| `linux_gio/servers.rs` | Recent servers in Nautilus's GTK file |
| `linux_volumes` | GVfs shares in the drive list, with Unmount |

- `connect` mounts, answering password and host key prompts; navigating away cancels it. A mounted share returns its local path, a server or network its URI to browse.
- `mounts` lists network FUSE folders; [phones and cameras](volumes.md#phones-and-cameras-through-gvfs) are apart (`device_mounts`).
- `mountinfo` does not change on GVfs mounts, so the mount tracker's signals refresh the drives.

## Interface

- "Network" lists `network:///` (WS-Discovery, DNS-SD, SMB), with a Type column. The address bar accepts `smb://` and other GVfs schemes.
- `request_tab_listing` connects first (`app/remote.rs`). Closing the dialog returns to the previous place.
- The `RemoteLogin` dialog offers user, domain, password, anonymous, and GTK's three "remember" choices. Oxyde stores nothing: GVfs or the keyring does.
- File dialogs offer the same network ([chooser](file-dialogs.md#the-chooser-window)).
- Network Properties opens the desktop's network settings (verified on GNOME only).

## Limits

- A waiting dialog cannot be cancelled by navigating; one credential request at a time.
- GVfs asks no host key for `localhost` and `127.0.0.1`.
- Without `gvfs-fuse`, shares are list-only (`browsed_by_uri`).
- A restored tab on an unmounted share goes home.
- A silent server blocks reads of its FUSE path uninterruptibly. Tabs give up after 30 s (`listing_limit`); closing Oxyde does not wait, but the process ends only once reads return.

## Testing

- `cargo test -p oxyde-platform-linux linux_gio`
- `--lib linux_gio -- --ignored recent_servers` (alone) and `a_cancelled_connection` (needs GVfs).
- SMB:

```sh
podman run -d --name oxyde-smb -p 4450:445 -e USER=oxyde -e PASS=secret \
  -v ~/oxyde-test/smb-share:/storage:Z docker.io/dockurr/samba:latest
OXYDE_SMB_URI=smb://127.0.0.1:4450/Shared OXYDE_SMB_USER=oxyde OXYDE_SMB_PASSWORD=secret \
  cargo test --offline -p oxyde-platform-linux --lib linux_gio -- --include-ignored --test-threads=1
```

- SFTP: the same with `OXYDE_SFTP_URI` against `podman run -d --name oxyde-sftp -p 2222:22 docker.io/atmoz/sftp:alpine oxyde:secret:::upload`, by LAN address.
- `dbus-monitor --session "type='signal',interface='org.gtk.vfs.MountTracker'"` shows mounts.
