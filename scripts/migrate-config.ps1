# ZenCopy: move a configuration written by an earlier version to the shape
# this version reads. For Windows; macOS and Linux have migrate-config.sh.
#
# Run it once, with ZenCopy not running: right-click this file and choose
# "Run with PowerShell", or
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File migrate-config.ps1
#
# Update ZenCopy first. The script works before the update as well, but a
# version before this one does not read what it writes, and makes a
# rules.json of its own again once a rule is changed there.
#
# It runs on Windows PowerShell 5.1, which every Windows 10 and 11 has, and
# on PowerShell 7. This file is ASCII only: Windows PowerShell reads a script
# with no byte-order mark in the system's code page.
#
# It covers every version that left a `version` file in the configuration
# folder (0.14.0 and later; a folder without one is not touched). Between
# those versions and this one, three things changed, and they are all this
# script moves:
#
#   - rules.json is gone. Its rules ("overrides") are the folder's own now,
#     in prompts\zencopy.json, and what each kind of copy runs is a setting
#     (kindPrompts in settings.json).
#   - A prompt is known by its file's name. A file that states another id in
#     its frontmatter is meant by its name wherever it was meant by that id.
#   - The pre-installed prompt "Auto" (0.14.0) is gone. A kind of copy that
#     ran it runs that kind's default, a rule that ran it is left out, and
#     its quick slot goes to a pre-installed prompt that has none. The same
#     is done for any prompt that is no longer there.
#
# rules.json is deleted once what it says has been moved, and nothing is kept
# of the files as they were. A second run finds nothing to do.

$ErrorActionPreference = 'Stop'

# Both the configuration and the settings store are in the roaming AppData.
$config = Join-Path $env:APPDATA 'app.zencopy'
$data = $config
# The pre-installed prompts of this version, in the order of the quick slots.
$builtins = @('zencopy-summarize', 'zencopy-explain', 'zencopy-translate', 'zencopy-polish', 'zencopy-custom')
$kinds = @('text', 'image', 'files')
# UTF-8 with no byte-order mark: the settings store does not read past one.
$utf8 = New-Object System.Text.UTF8Encoding($false)

# Keep the window until what it says has been read: started from the
# Explorer, it closes with the script.
function Wait-ForReader {
    if (-not [Console]::IsInputRedirected) {
        [void](Read-Host 'Press Enter to close')
    }
}

function Stop-Unchanged([string]$why) {
    Write-Host "ZenCopy: $why"
    Write-Host 'Nothing was changed.'
    Wait-ForReader
    exit 1
}

# The JSON object a file holds: 'none' for no file or an empty one, 'bad' for
# one that is no JSON object.
function Read-Object([string]$path) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        return @{ State = 'none' }
    }
    $text = [System.IO.File]::ReadAllText($path, $utf8)
    if ($text.Trim().Length -eq 0) {
        return @{ State = 'none' }
    }
    try {
        $value = ConvertFrom-Json -InputObject $text
    } catch {
        return @{ State = 'bad' }
    }
    if ($value -is [System.Management.Automation.PSCustomObject]) {
        return @{ State = 'ok'; Value = $value }
    }
    return @{ State = 'bad' }
}

# The id a prompt file states in its frontmatter, if it states one.
function Get-StatedId([string]$path) {
    $lines = @([System.IO.File]::ReadAllText($path, $utf8) -split "`r?`n")
    $at = 0
    while ($at -lt $lines.Count -and $lines[$at].Trim().Length -eq 0) {
        $at++
    }
    if ($at -ge $lines.Count -or $lines[$at].Trim() -cne '---') {
        return $null
    }
    for ($at++; $at -lt $lines.Count; $at++) {
        $line = $lines[$at]
        if ($line.TrimEnd() -ceq '---') {
            return $null
        }
        if ($line -cmatch '^id:\s*(.*?)\s*$') {
            $id = $Matches[1]
            if ($id -cmatch '^([''"])(.*)\1$') {
                $id = $Matches[2]
            }
            if ($id.Length -gt 0) {
                return $id
            }
            return $null
        }
    }
    return $null
}

function Write-Object([string]$path, $object) {
    $text = (ConvertTo-Json -InputObject $object -Depth 64) + "`n"
    [System.IO.File]::WriteAllText($path, $text, $utf8)
}

if (-not (Test-Path -LiteralPath (Join-Path $config 'version') -PathType Leaf)) {
    Stop-Unchanged "no version file in $config, so this is no configuration this script can migrate."
}
if ($null -ne (Get-Process -Name 'zencopy' -ErrorAction SilentlyContinue)) {
    Stop-Unchanged 'ZenCopy is running. Quit it from its tray menu, then run this again.'
}

$promptsDir = Join-Path $config 'prompts'
$rulesFile = Join-Path $config 'rules.json'
$folderFile = Join-Path $promptsDir 'zencopy.json'
$settingsFile = Join-Path $data 'settings.json'

# What every prompt that is there was known by, and what it is known by now:
# its file's name. The earlier versions read the files in the order of their
# names, and of two that stated one id the first counted. A file's name
# stands for the file as well, where it is nobody's id: that is what this
# version writes, and what a second run of this script finds. Ids differ by
# case, which a plain PowerShell table would not tell apart.
$nameOf = New-Object System.Collections.Hashtable ([System.StringComparer]::Ordinal)
foreach ($builtin in $builtins) {
    $nameOf[$builtin] = $builtin
}
if (Test-Path -LiteralPath $promptsDir -PathType Container) {
    $files = @(Get-ChildItem -LiteralPath $promptsDir -File | Where-Object { $_.Extension -ceq '.md' } | Sort-Object Name)
    foreach ($file in $files) {
        $id = Get-StatedId $file.FullName
        if ($null -eq $id) {
            $id = $file.BaseName
        }
        # An id under the pre-installed prompts' prefix was never read.
        if (-not $id.StartsWith('zencopy-', [System.StringComparison]::Ordinal) -and -not $nameOf.ContainsKey($id)) {
            $nameOf[$id] = $file.BaseName
        }
    }
    foreach ($file in $files) {
        $name = $file.BaseName
        if ($name -cnotmatch '^(zencopy-|\.)' -and -not $nameOf.ContainsKey($name)) {
            $nameOf[$name] = $name
        }
    }
}

$rulesThere = Test-Path -LiteralPath $rulesFile -PathType Leaf
$rules = Read-Object $rulesFile
$folder = Read-Object $folderFile
$settings = Read-Object $settingsFile
if ($folder.State -eq 'bad') {
    Stop-Unchanged 'prompts\zencopy.json is no JSON object. Mend it or remove it, then run this again.'
}
if ($settings.State -eq 'bad') {
    Stop-Unchanged 'settings.json is no JSON object. Mend it or remove it, then run this again.'
}
if ($folder.State -eq 'none') {
    $folder.Value = New-Object PSObject
}
if ($settings.State -eq 'none') {
    $settings.Value = New-Object PSObject
}
$keptRules = $folder.Value.PSObject.Properties['rules']
if ($null -ne $keptRules -and $keptRules.Value -isnot [array]) {
    Stop-Unchanged '"rules" in prompts\zencopy.json is no list. Mend it, then run this again.'
}

# The rules, and what each kind of copy runs. A file that could not be read
# was not in use: the earlier versions ran their defaults then.
$moved = New-Object System.Collections.ArrayList
$leftOut = New-Object System.Collections.ArrayList
$choice = New-Object System.Collections.Hashtable ([System.StringComparer]::Ordinal)
if ($rules.State -eq 'ok') {
    $overrides = $rules.Value.PSObject.Properties['overrides']
    if ($null -ne $overrides -and $overrides.Value -is [array]) {
        foreach ($rule in $overrides.Value) {
            $ran = $null
            if ($rule -is [System.Management.Automation.PSCustomObject]) {
                $ran = $rule.PSObject.Properties['prompt']
            }
            if ($null -ne $ran -and $ran.Value -is [string]) {
                if (-not $nameOf.ContainsKey($ran.Value)) {
                    [void]$leftOut.Add($ran.Value)
                    continue
                }
                $ran.Value = $nameOf[$ran.Value]
            }
            [void]$moved.Add($rule)
        }
    }
    foreach ($kind in $kinds) {
        $ran = $rules.Value.PSObject.Properties[$kind]
        if ($null -ne $ran -and $ran.Value -is [string]) {
            # A prompt that is not there any more: the kind's default.
            if ($nameOf.ContainsKey($ran.Value)) {
                $choice[$kind] = $nameOf[$ran.Value]
            }
        } else {
            # No prompt was named for the kind: it ran nothing.
            $choice[$kind] = $null
        }
    }
}

$folderChanged = $moved.Count -gt 0
if ($folderChanged) {
    $all = New-Object System.Collections.ArrayList
    if ($null -ne $keptRules) {
        foreach ($rule in $keptRules.Value) {
            [void]$all.Add($rule)
        }
    }
    foreach ($rule in $moved) {
        [void]$all.Add($rule)
    }
    $folder.Value | Add-Member -NotePropertyName 'rules' -NotePropertyValue $all.ToArray() -Force
}

# A kind of copy the settings already say something of keeps that.
$settingsChanged = $false
$keptChoices = $settings.Value.PSObject.Properties['kindPrompts']
if ($null -ne $keptChoices -and $keptChoices.Value -is [System.Management.Automation.PSCustomObject]) {
    $choices = $keptChoices.Value
} else {
    $choices = New-Object PSObject
}
foreach ($kind in $kinds) {
    if (-not $choice.ContainsKey($kind) -or $null -ne $choices.PSObject.Properties[$kind]) {
        continue
    }
    # A kind that ran nothing is there with no prompt: null in the file.
    $choices.PSObject.Properties.Add((New-Object System.Management.Automation.PSNoteProperty($kind, $choice[$kind])))
    $settingsChanged = $true
}
if ($settingsChanged) {
    $settings.Value | Add-Member -NotePropertyName 'kindPrompts' -NotePropertyValue $choices -Force
}

# The quick slots: one prompt for each. A slot whose prompt is not there goes
# to the first pre-installed prompt that is in no slot.
$keptSlots = $settings.Value.PSObject.Properties['quickPrompts']
if ($null -ne $keptSlots -and $keptSlots.Value -is [array] -and $keptSlots.Value.Count -eq $builtins.Count) {
    $slots = New-Object System.Collections.ArrayList
    $named = $true
    foreach ($slot in $keptSlots.Value) {
        if ($slot -isnot [string]) {
            $named = $false
            break
        }
        if ($nameOf.ContainsKey($slot)) {
            [void]$slots.Add($nameOf[$slot])
        } else {
            [void]$slots.Add($null)
        }
    }
    if ($named) {
        for ($at = 0; $at -lt $slots.Count; $at++) {
            if ($null -ne $slots[$at]) {
                continue
            }
            foreach ($builtin in $builtins) {
                if (-not $slots.Contains($builtin)) {
                    $slots[$at] = $builtin
                    break
                }
            }
        }
        if (($slots -join "`n") -cne ($keptSlots.Value -join "`n")) {
            $keptSlots.Value = $slots.ToArray()
            $settingsChanged = $true
        }
    }
}

if (-not $rulesThere -and -not $folderChanged -and -not $settingsChanged) {
    Write-Host 'ZenCopy: nothing to migrate. This configuration is in the current shape.'
    Wait-ForReader
    exit 0
}

if ($folderChanged) {
    [void](New-Item -ItemType Directory -Path $promptsDir -Force)
    Write-Object $folderFile $folder.Value
}
if ($settingsChanged) {
    [void](New-Item -ItemType Directory -Path $data -Force)
    Write-Object $settingsFile $settings.Value
}
if ($rulesThere) {
    Remove-Item -LiteralPath $rulesFile
}

Write-Host 'ZenCopy: migrated.'
if ($rules.State -eq 'ok') {
    Write-Host "  $($moved.Count) rule(s) moved from rules.json to prompts\zencopy.json"
}
if ($rulesThere -and $rules.State -ne 'ok') {
    Write-Host '  rules.json did not read as rules, so it was not in use: deleted'
}
foreach ($id in $leftOut) {
    Write-Host "  a rule that ran `"$id`" was left out: that prompt is not there"
}
if ($settingsChanged) {
    Write-Host '  what each kind of copy runs, and the quick slots: now in settings.json'
}
Wait-ForReader
