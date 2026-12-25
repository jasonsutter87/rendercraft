# Installs RenderCraft with its setup, starts it, installs over it while it runs, and takes it off again:
#
#   packaging/try-windows.ps1 RenderCraft-0.3.2-windows-setup.exe RenderCraft-0.3.2-windows.zip 0.3.2
#
# For a computer that is thrown away: it ends without RenderCraft.
param([string]$Setup, [string]$Zip, [string]$Version)
$ErrorActionPreference = 'Stop'
function Must($What, $Is) { if (-not $Is) { throw "not so: $What" } else { "ok: $What" } }
function Silently($Exe) { (Start-Process $Exe /S -Wait -PassThru).ExitCode }

$folder = "$env:LOCALAPPDATA\Programs\RenderCraft"
$app = "$folder\RenderCraft.exe"
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\RenderCraft.lnk"
$listed = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\RenderCraft'
$Setup = (Resolve-Path $Setup).Path

Must 'it asks for no administrator' ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($Setup)).Contains('level="asInvoker"'))
Must 'it installs' ((Silently $Setup) -eq 0)
$zipped = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
Expand-Archive $Zip $zipped
foreach ($f in Get-ChildItem "$zipped\RenderCraft") {
  Must "$($f.Name) is the one in the .zip" ((Get-FileHash $f).Hash -eq (Get-FileHash "$folder\$($f.Name)").Hash)
}
Must 'it starts' ((& $app --version | Out-String).Trim() -eq "RenderCraft $Version")
Must 'the Start menu has it' ((New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath -eq $app)
$says = Get-ItemProperty "HKCU:\$listed"
Must 'Windows lists it, with its version' ($says.DisplayName -eq 'RenderCraft' -and $says.DisplayVersion -eq $Version)
Must 'for this person only' (-not (Test-Path "HKLM:\$listed") -and -not (Test-Path "HKLM:\SOFTWARE\WOW6432Node\$($listed.Substring(9))"))

# while it runs (serve: it waits for commands)
$how = New-Object Diagnostics.ProcessStartInfo $app, 'serve'
$how.UseShellExecute = $false
$how.RedirectStandardInput = $true
$running = [Diagnostics.Process]::Start($how)
Start-Sleep 2
Must 'it runs' (-not $running.HasExited)
Must 'a new version goes in while it runs' ((Silently $Setup) -eq 0 -and (Test-Path $app))
$running.Kill(); $running.WaitForExit()

$running = [Diagnostics.Process]::Start($how)
Start-Sleep 2
# (_? keeps the uninstaller where it is, instead of in a copy of itself that can't be waited for)
$off = Start-Process "$folder\uninstall.exe" "/S _?=$folder" -Wait -PassThru
Must 'it stays, whole, if it is open when it is uninstalled' ($off.ExitCode -ne 0 -and (Test-Path $app) -and (Test-Path $link) -and (Test-Path "HKCU:\$listed"))
$running.Kill(); $running.WaitForExit()

# what an update leaves for a while, and what SketchCraft notes beside it
Set-Content "$folder\.old-RenderCraft.exe", "$folder\RenderCraft.version" 'x'
$null = Silently "$folder\uninstall.exe"
for ($i = 0; $i -lt 60 -and ((Test-Path $folder) -or (Test-Path "HKCU:\$listed")); $i++) { Start-Sleep 1 }
Must 'nothing is left' (-not (Test-Path $folder) -and -not (Test-Path $link) -and -not (Test-Path "HKCU:\$listed"))
