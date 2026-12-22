# The members inherit [workspace.package]. Historical revisions, which release checks
# still compare, name their version in [package].
function Get-ManifestVersion([string[]]$Lines) {
    $section = ''
    $legacy = $null
    for ($i = 0; $i -lt $Lines.Length; $i++) {
        if ($Lines[$i] -match '^\s*\[') {
            $section = $Lines[$i].Split('#')[0].Trim()
        } elseif ($Lines[$i] -match '^\s*version\s*=\s*"([^"]+)"') {
            $entry = [pscustomobject]@{ Version = $Matches[1]; Index = $i }
            if ($section -eq '[workspace.package]') { return $entry }
            if ($section -eq '[package]') { $legacy = $entry }
        }
    }
    if ($legacy) { return $legacy }
    throw 'Missing version in [workspace.package] or [package].'
}
