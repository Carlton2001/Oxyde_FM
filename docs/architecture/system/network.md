# Network shares

On Linux, as Nautilus, Oxyde asks GIO to mount a location through GVfs, then browses its local FUSE path with ordinary file operations. On Windows, `\\server\share` paths and mapped drives are the system's own; a server that refuses the session asks to [sign in](#windows-sign-in).

## Layers

| Code | Role |
| --- | --- |
| `platform/remote.rs` (`oxyde-platform-api`) | `RemotePrompt`, `RemoteAnswer`, `RemoteLocation`, `RemoteError` |
| `linux_gio.rs` | GIO loaded at runtime; without GLib only the network is missing |
| `linux_gio/servers.rs` | Recent servers in Nautilus's GTK file |
| `linux_volumes` | GVfs shares in the drive list, with Unmount |

- `connect` mounts, answering password and host key prompts; navigating away cancels it. A mounted share returns its local path, a server or network its URI to browse.
- `mounts` lists network FUSE folders; [phones and cameras](volumes.md#phones-and-cameras-through-gvfs) are apart (`device_mounts`).
- `mountinfo` does not change on GVfs mounts, so the mount tracker's signals refresh the drives.

## Linux interface

- "Network" lists `network:///` (WS-Discovery, DNS-SD, SMB), with a Type column. The address bar accepts `smb://` and other GVfs schemes.
- `request_tab_listing` connects first (`app/remote.rs`). Closing the dialog returns to the previous place; closing the tab or its window cancels the connection and its prompt.
- The `RemoteLogin` dialog offers user, domain, password, anonymous, and GTK's three "remember" choices. Oxyde stores nothing: GVfs or the keyring does.
- File dialogs offer the same network ([chooser](file-dialogs.md#the-chooser-window)).
- Network Properties opens the desktop's network settings (verified on GNOME only).

## Linux limits

- A waiting dialog cannot be cancelled by navigating; one credential request at a time.
- GVfs asks no host key for `localhost` and `127.0.0.1`.
- Without `gvfs-fuse`, shares are list-only (`browsed_by_uri`).
- A restored tab on an unmounted share goes home.
- A silent server blocks reads of its FUSE path uninterruptibly. Tabs give up after 30 s (`listing_limit`); closing Oxyde does not wait, but the process ends only once reads return.

## Windows sign-in

- A tab lists first. Only a refusal that signing in may lift (`sign_in_may_help`) goes to `connect_remote` (`windows_share_login.rs`), then the tab is listed once more: wrong or missing credentials (86, 1244, 1312, 1326), account restrictions (1327 to 1331, 1385, 1793, 1907, 1909), a blocked guest (1272), access denied (5), 1219, and 1203 when a server's share list answers within 10 s.
- A silent or unknown server shows its error.
- A share that answers is never asked about: a refused folder inside it shows the refusal. A share itself denied to the session (5) asks once, as Explorer does, since another account may open it; denied again, it shows the refusal. `\\server` signs in through `IPC$`.
- The dialog is the system's (`CredUIPromptForWindowsCredentialsW`, `windows_credential_dialog.rs`), over the tab's window, on a thread of its own. It asks again with the reason; Cancel returns to the previous place. Closing the tab or its window gives up the sign-in.
- "Remember my credentials" writes a Windows credential of the server once it is accepted, except for WebDAV; `.\name` is kept as `server\name`, and a credential Windows refuses to keep is reported. Oxyde stores nothing.
- One dialog at a time; tabs that waited for a cancelled one of their server do not ask again. A background tab asks once shown; a list already shown is refreshed without asking.
- The connection has no drive letter and lasts until logoff. A server already connected under another name (1219) is reported in a notification.

### Limits

- Mapped drive letters, the sidebar tree, breadcrumb menus and path completion never ask. Neither do `\\.\`, `\\wsl$` and `\\wsl.localhost`.
- Oxyde cannot close the dialog: if Oxyde quits meanwhile, it stays until answered or closed.
- Not verified: WebDAV, domain accounts, expired passwords.

## Testing

- `cargo test -p oxyde-platform-windows --lib windows_share_login`. Against a real server, set `OXYDE_SMB_SHARE` (`\\address\Shared`), `OXYDE_SMB_USER` and `OXYDE_SMB_PASSWORD`, then `--lib a_real_server -- --ignored`. Windows only speaks port 445: run Samba on an address of its own (WSL distribution or VM), and one not signed in to since logon.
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
