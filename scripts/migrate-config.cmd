<# :
@echo off
rem A double click has cmd.exe run these lines: they hand this same file to
rem Windows PowerShell, for which they are a comment, and keep the window open
rem until a key is pressed. What is handed over is the file's text: PowerShell
rem runs a file only if it is a .ps1, and only if the execution policy lets it.
setlocal
rem In a variable, not in the command: the path may hold an apostrophe.
set "ZENCOPY_SCRIPT=%~f0"
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -Command "Invoke-Expression (Get-Content -Raw -LiteralPath $env:ZENCOPY_SCRIPT)"
set "code=%ERRORLEVEL%"
pause
exit /b %code%
#>

# ZenCopy: move a configuration written by an earlier version to the shape
# this version reads. For Windows.
#
# Run it once: double-click this file. If ZenCopy is running, it is closed
# while the files are written, and started again.
#
# Update ZenCopy first. The script works before the update as well, but a
# version before this one does not read what it writes, and makes a
# rules.json of its own again once a rule is changed there.
#
# It runs on Windows PowerShell 5.1, which every Windows 10 and 11 has. This
# file is ASCII only: it is read in the system's code page.
#
# It covers every version that left a `version` file in the configuration
# folder (0.14.0 and later; a folder without one is not touched). Between
# those versions and this one, five things changed, and they are all this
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
#   - A rule names a prompt's file with its .md (mail/reply.md), where 0.19.0
#     wrote the name without it: the rules of prompts\zencopy.json are
#     renamed, and the ones you turned off with them. The rules of any other
#     prompt folder - one you added, one inside your own - are that folder's
#     file's to change: add the .md there, or choose the rule's prompt again
#     in the settings window.
#   - What you say of yourself ("About you") is a file of its own, user-context.md
#     beside settings.json, where settings.json kept it (userContext): the
#     text is moved there. Where that file is there already, settings.json
#     is left as it is.
#
# rules.json is deleted once what it says has been moved, and nothing is kept
# of the files as they were. What is written is JSON as ZenCopy writes it:
# two spaces a level, and line feeds. A second run finds nothing to do.

$ErrorActionPreference = 'Stop'

# Both the configuration and the settings store are in the roaming AppData.
$config = Join-Path $env:APPDATA 'app.zencopy'
$data = $config
# The pre-installed prompts of this version, in the order of the quick slots.
$builtins = @('zencopy-summarize', 'zencopy-explain', 'zencopy-translate', 'zencopy-polish', 'zencopy-custom')
$kinds = @('text', 'image', 'files')
# UTF-8 with no byte-order mark: the settings store does not read past one.
$utf8 = New-Object System.Text.UTF8Encoding($false)

function Stop-Unchanged([string]$why) {
    Write-Host "ZenCopy: $why"
    Write-Host 'Nothing was changed.'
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

# JSON laid out as ZenCopy writes it: two spaces a level, a space after a
# colon, and line feeds. ConvertTo-Json's own layout is this PowerShell's
# alone, so it is asked for the text with no layout at all, which is laid out
# here: outside a string, only the brackets, the commas and the colons count.
function Format-Json([string]$compact) {
    $out = New-Object System.Text.StringBuilder
    $depth = 0
    $inString = $false
    for ($at = 0; $at -lt $compact.Length; $at++) {
        $c = [string]$compact[$at]
        if ($inString) {
            [void]$out.Append($c)
            if ($c -ceq '\') {
                # What follows a backslash is the string's, a quote too.
                $at++
                [void]$out.Append($compact[$at])
            } elseif ($c -ceq '"') {
                $inString = $false
            }
        } elseif ($c -ceq '"') {
            $inString = $true
            [void]$out.Append($c)
        } elseif ($c -ceq '{' -or $c -ceq '[') {
            [void]$out.Append($c)
            $next = [string]$compact[$at + 1]
            if ($next -ceq '}' -or $next -ceq ']') {
                # Nothing in it: it stays on its line.
                [void]$out.Append($next)
                $at++
            } else {
                $depth++
                [void]$out.Append("`n" + ('  ' * $depth))
            }
        } elseif ($c -ceq '}' -or $c -ceq ']') {
            $depth--
            [void]$out.Append("`n" + ('  ' * $depth) + $c)
        } elseif ($c -ceq ',') {
            [void]$out.Append(",`n" + ('  ' * $depth))
        } elseif ($c -ceq ':') {
            [void]$out.Append(': ')
        } else {
            [void]$out.Append($c)
        }
    }
    return $out.ToString()
}

function Write-Object([string]$path, $object) {
    $text = (Format-Json (ConvertTo-Json -InputObject $object -Depth 64 -Compress)) + "`n"
    [System.IO.File]::WriteAllText($path, $text, $utf8)
}

# What a rule calls a prompt: a file of its folder by the file's name there,
# .md and all, and a pre-installed prompt - a name of one part under their
# prefix - by its id. 0.19.0 wrote a file's name without its .md.
function Get-RuleName([string]$name) {
    if ($name -cmatch '\Azencopy-[^/]*\z' -or $name.EndsWith('.md', [System.StringComparison]::Ordinal)) {
        return $name
    }
    return "$name.md"
}

# Have every rule of a list call its prompt that way; how many did not.
function Rename-In($list) {
    $renamed = 0
    foreach ($rule in $list) {
        if ($rule -isnot [System.Management.Automation.PSCustomObject]) {
            continue
        }
        $ran = $rule.PSObject.Properties['prompt']
        if ($null -eq $ran -or $ran.Value -isnot [string]) {
            continue
        }
        $name = Get-RuleName $ran.Value
        if ($name -cne $ran.Value) {
            $ran.Value = $name
            $renamed++
        }
    }
    return $renamed
}

if (-not (Test-Path -LiteralPath (Join-Path $config 'version') -PathType Leaf)) {
    Stop-Unchanged "no version file in $config, so this is no configuration this script can migrate."
}

$promptsDir = Join-Path $config 'prompts'
$rulesFile = Join-Path $config 'rules.json'
$folderFile = Join-Path $promptsDir 'zencopy.json'
$settingsFile = Join-Path $data 'settings.json'
$contextFile = Join-Path $data 'user-context.md'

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
                $ran.Value = Get-RuleName $nameOf[$ran.Value]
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

# The rules that are there already: 0.19.0's, which name a file without its
# .md - and the ones you turned off, which the settings keep as the rules say
# them, whichever folder's they are.
$renamed = 0
if ($null -ne $keptRules) {
    $renamed = Rename-In $keptRules.Value
}
$offRenamed = 0
$keptOff = $settings.Value.PSObject.Properties['rulesOff']
if ($null -ne $keptOff -and $keptOff.Value -is [array]) {
    $offRenamed = Rename-In $keptOff.Value
}

$folderChanged = $moved.Count -gt 0 -or $renamed -gt 0
if ($moved.Count -gt 0) {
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
$kindsChanged = $false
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
    $kindsChanged = $true
}
if ($kindsChanged) {
    $settings.Value | Add-Member -NotePropertyName 'kindPrompts' -NotePropertyValue $choices -Force
}

# The quick slots: one prompt for each. A slot whose prompt is not there goes
# to the first pre-installed prompt that is in no slot. A prompt this script
# cannot see - one in a subfolder, or in a folder you added, which 0.19.0
# knows by a path - keeps its slot.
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
        } elseif ($slot.Contains('/')) {
            [void]$slots.Add($slot)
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
            $kindsChanged = $true
        }
    }
}

# What you say of yourself: a file of its own now, with line feeds and one to
# end it. Where the file is there already, the settings keep what they say.
$context = $null
$contextDropped = $false
$keptContext = $settings.Value.PSObject.Properties['userContext']
if ($null -ne $keptContext -and $keptContext.Value -is [string]) {
    $text = ($keptContext.Value -replace "`r`n?", "`n").Trim([char[]]" `t`n")
    if ($text.Length -eq 0 -or -not (Test-Path -LiteralPath $contextFile)) {
        if ($text.Length -gt 0) {
            $context = $text
        }
        $settings.Value.PSObject.Properties.Remove('userContext')
        $contextDropped = $true
    }
}
$settingsChanged = $kindsChanged -or $offRenamed -gt 0 -or $contextDropped

if (-not $rulesThere -and -not $folderChanged -and -not $settingsChanged) {
    Write-Host 'ZenCopy: nothing to migrate. This configuration is in the current shape.'
    exit 0
}

# ZenCopy keeps the settings in memory and writes them back as it knows them,
# so it must not run while they are written; reading them beside it, as above,
# does no harm. It is ended outright, since a request to close only hides its
# windows, and started again even where a file could not be written. Only the
# one of whoever runs this is meant: others may be signed in to the same
# computer.
$session = (Get-Process -Id $PID).SessionId
$running = @(Get-Process -Name 'zencopy' -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $session })
if ($running.Count -gt 0) {
    $app = $running[0].Path
    $running | Stop-Process
    $running | Wait-Process
}
try {
    # In this order, a second run finishes what a failed one began: the rules
    # join their list last, right before the file they come from is deleted.
    if ($settingsChanged) {
        [void](New-Item -ItemType Directory -Path $data -Force)
        if ($null -ne $context) {
            [System.IO.File]::WriteAllText($contextFile, $context + "`n", $utf8)
        }
        Write-Object $settingsFile $settings.Value
    }
    if ($folderChanged) {
        [void](New-Item -ItemType Directory -Path $promptsDir -Force)
        Write-Object $folderFile $folder.Value
    }
    if ($rulesThere) {
        Remove-Item -LiteralPath $rulesFile
    }
} finally {
    if ($running.Count -gt 0) {
        # From its own folder: started from this file's, it would keep that
        # one from being deleted for as long as it runs.
        Start-Process -FilePath $app -WorkingDirectory (Split-Path -Parent $app)
    }
}

Write-Host 'ZenCopy: migrated.'
if ($rules.State -eq 'ok') {
    Write-Host "  $($moved.Count) rule(s) moved from rules.json to prompts\zencopy.json"
}
if ($rulesThere -and $rules.State -ne 'ok') {
    Write-Host '  rules.json did not read as rules, so it was not in use: deleted'
}
if ($renamed -gt 0) {
    Write-Host "  $renamed rule(s) of prompts\zencopy.json now name their prompt's file with its .md"
}
if ($offRenamed -gt 0) {
    Write-Host "  $offRenamed rule(s) you turned off: renamed the same way"
}
foreach ($id in $leftOut) {
    Write-Host "  a rule that ran `"$id`" was left out: that prompt is not there"
}
if ($kindsChanged) {
    Write-Host '  what each kind of copy runs, and the quick slots: now in settings.json'
}
if ($null -ne $context) {
    Write-Host '  what you say of yourself (About you): now in user-context.md, beside settings.json'
}
if ($running.Count -gt 0) {
    Write-Host 'ZenCopy was closed for this, and has been started again.'
}
