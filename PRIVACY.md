# Privacy policy

This policy covers Oxyde 2.x on Windows and Linux, in every edition: installer,
portable, Linux packages and builds from source.

## Summary

- Oxyde has no telemetry, analytics, crash reporting or advertising.
- The publisher collects no data and runs no server.
- Your files, settings and history stay on your computer.
- The only network request Oxyde makes on its own is the update check described below.

## Network access

### Update check

About 30 seconds after it starts, and when you click **Check for updates**, Oxyde
downloads a small file listing the latest release:

`https://github.com/Carlton2001/Oxyde_FM/releases/latest/download/latest.json`

When you choose to install an update, Oxyde downloads the release from the same
GitHub releases page. It checks the release's signature before running it.

These requests send nothing about you, your files or your settings. Like any download,
they reveal your IP address and the usual HTTP headers to GitHub. GitHub's own
[privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement)
applies to them.

Copies built from source or placed by hand never check for updates.

### Locations you open

Oxyde only contacts network locations you open yourself: network shares, WebDAV
servers, cloud folders and similar. It sends them only the requests needed to browse
and change your files.

## Data stored on your computer

Oxyde stores the data below only on your computer, and only to make the application
work. None of it is ever transmitted.

| Data | Purpose | How long it is kept |
| --- | --- | --- |
| `config.json`: preferences, themes, favorites, pinned items, window placement and the session (open windows, tabs and their folders) | Restore your settings and windows | Until you change them or remove the folder |
| `oxyde.log` and `oxyde.previous.log` | Diagnose problems. They can contain file and folder paths and error messages. | One session writes at most 32 MiB. At startup, a log larger than 2 MiB replaces the previous one, so at most two logs are kept. |
| `interrupted\` folder (recovery notes) | Remove partial files left by a copy, move or extraction that was interrupted (crash, forced exit). | Removed when the operation ends, or at the next start |
| Icon and thumbnail caches | Display folders faster | Until you clear them (**Settings › Clear cache**) or uninstall |
| Temporary files (archive contents opened for viewing, files being written, downloaded updates) | Work on archives and copies safely | Removed when the operation ends, at exit or at the next start |

Archive passwords are kept in memory only and forgotten when Oxyde exits.
They are never written to disk.

Oxyde does not store the passwords of network shares. When you ask to remember one,
the system keeps it: the Credential Manager on Windows, the keyring on Linux.

### Where the data is stored

| Edition | Settings, session, logs, recovery notes | Caches |
| --- | --- | --- |
| Windows (installer, winget) | `%APPDATA%\Oxyde` | `%LOCALAPPDATA%\Oxyde` |
| Linux | `~/.config/Oxyde` | `~/.cache/Oxyde` |
| Portable | the `data` folder next to `oxyde.exe` | `data\cache` |

Temporary files go to the system temporary folder, or `data\temp` in portable mode.

### Deleting your data

- **Caches:** **Settings › Clear cache**, or delete the caches folder.
- **Everything:** close Oxyde and delete the folders listed above.
- **Windows uninstaller:** it always removes the caches, and asks whether to remove
  your settings, session and logs too.

## Changes to this policy

Changes to this policy are published in this file. Its history in the repository shows
what changed and when.

## Contact

Ask questions on the [issue tracker](https://github.com/Carlton2001/Oxyde_FM/issues).
