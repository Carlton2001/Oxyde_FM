# Enterprise networks

Situations met on company networks that Oxyde may handle differently from Explorer. Most are hypotheses, not verified failures. Track each one here: status, how to simulate it, and the result.

Statuses: **fixed**, **to test**, **not simulable** (needs infrastructure we lack), **out of scope**.

## Reference case: issue #13

A read-only share whose parents can be traversed but not listed made source selection fail with os error 5 (N1). The reporter could in fact list every folder: the real cause was N16, opens asking for more than reading. The remaining limit is in [security status](../security/status.md#r4-identity-and-provenance).

## Local test share

Windows 11 Pro, elevated PowerShell. This reproduces #13 and serves as the base for the other cases.

```powershell
$user = 'oxyde_test'; $pw = Read-Host 'Password'
New-LocalUser -Name $user -Password (ConvertTo-SecureString $pw -AsPlainText -Force) -PasswordNeverExpires
$root = 'C:\OxydeShareTest'; New-Item -ItemType Directory -Force "$root\Engineering\Dokumentation" | Out-Null
Set-Content "$root\Engineering\Dokumentation\test.xlsx" 'test'
icacls $root /inheritance:r /grant:r '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-18:(OI)(CI)F' "$env:USERDOMAIN\${env:USERNAME}:(OI)(CI)F" "${user}:(X,RA)"
icacls "$root\Engineering" /grant "${user}:(X,RA)"
icacls "$root\Engineering\Dokumentation" /grant "${user}:(OI)(CI)RX"
New-SmbShare -Name OxydeRO -Path $root -ReadAccess $user, "$env:USERDOMAIN\$env:USERNAME"
```

Then, **not elevated**: `net use T: \\127.0.0.1\OxydeRO <password> /user:<computer>\oxyde_test /persistent:no`. Use `127.0.0.1`, not the computer name, which already has a session under another identity (error 1219). Cleanup: `net use T: /delete`, `Remove-SmbShare OxydeRO`, `Remove-LocalUser oxyde_test`, delete the folder.

## Cases

| # | Situation | Status |
| --- | --- | --- |
| N1 | Parents traversable but not listable | fixed |
| N2 | DFS namespace | partly tested |
| N3 | Access-based enumeration | tested, known limit |
| N4 | File open elsewhere (Excel) | fixed |
| N5 | Drop folder (create, no modify or delete) | fixed |
| N6 | Samba, NAS, WSL share | tested |
| N7 | Azure Files, high latency | not simulable |
| N8 | Offline files, redirected folders | not simulable |
| N9 | OneDrive files online only | fixed |
| N10 | SharePoint over WebDAV | fixed, with limits |
| N11 | `subst`, VeraCrypt, rclone, Google Drive | `subst` tested |
| N12 | Long server paths behind a short drive | tested |
| N13 | Same server under two identities | out of scope |
| N14 | Antivirus, DLP, Defender ASR | not simulable |
| N15 | Novell through the NCP client | out of scope |
| N16 | List and read without "Read permissions" | fixed |

### N1 Parents not listable

Source selection skips refused ancestors and resumes the no-reparse walk below them. Simulate with the local share.

### N2 DFS

Risk: the canonical path differs from the typed one, so "destination inside source" or copy onto itself go undetected, and DFS links, being reparse points of their own kind, may be left out. A file behind a server junction copies; the junction itself copies [as a link](../architecture/files/links.md#windows). Real DFS needs Windows Server.

### N3 Access-based enumeration

Simulate with `Set-SmbShare OxydeRO -FolderEnumerationMode AccessBased`. Hidden entries stay hidden, and copying onto a hidden name fails with "file exists", leaving it intact. A copy into its own folder does not try the next name after a hidden one. Safe, left as is.

### N4 File open elsewhere

The copy source now shares writing, as Explorer; a writer can still change the file during the copy. Simulate by opening it in Excel.

### N5 Drop folder

New files are written directly under their name and re-read with read access only. A cancelled copy leaves an empty file the notice names. A refused alternate stream is dropped, as Explorer does. Replacing, Undo and rollback still need delete access.

### N6 Samba, NAS, WSL

Tested on WSL (Fedora): browsing, previews, case variants, copy, rename, move, Undo, read-only files. Linux links and FIFOs are reparse points without content: transfers [ask about them](../architecture/files/links.md#windows), and a broken link cannot be deleted from Windows, which is reported. `:` shows as a substitute character.

### N9 Online-only files

A file whose content is not on disk gets neither tooltip preview nor grid thumbnail, so hovering does not download it. Opening a preview does. Simulate with `attrib +U -P`.

### N10 WebDAV

The redirector gives every object file ID 0 and serial 0. Such objects are identified by exact path, without creation date ([R4](../security/status.md#r4-identity-and-provenance)): a file replaced under the same name is not detected, and on case-insensitive servers two spellings count as two objects. Simulate with WsgiDAV.

### N11 Third-party drives

On `subst`, the drive and its target are recognized as the same place. Delete has no Recycle Bin there, as in Explorer. rclone and WinFsp are untested.

### N12 Long paths

Tested with 310 characters on the server: all operations work, no change needed.

### N16 Missing read permissions

`GENERIC_READ` also asks `READ_CONTROL` and `FILE_READ_EA`. Holding parents and opening sources ask only `FILE_READ_DATA | FILE_READ_ATTRIBUTES | SYNCHRONIZE`. Simulate with `icacls <folder> /grant user:(OI)(CI)(RD,X,RA,S)`.

## Policy

Oxyde is not recommended for company environments: their combinations of servers, permissions and filters cannot all be tested. Fixes stay welcome when a report gives enough detail to reproduce.
