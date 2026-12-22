# Tries the built Windows programs with planted libraries (DASA-1.5.2): a copy of the program in a
# folder of its own, and beside it a library under every name packaging/windows/mailcraft.manifest
# lists and every name the program is seen to load, each of which writes its name down when it is
# loaded. None may be. A small program without the protection shows first that the trap works.
#
#   packaging/ci/planted-dll.ps1 -Bin target/x86_64-pc-windows-msvc/release
#
# For a throwaway computer (a CI runner): needs Visual Studio's C compiler, and opens a window on
# the sample mailbox. The programs run as they are; only the planted libraries are made here.
param([Parameter(Mandatory)] [string] $Bin)
$ErrorActionPreference = 'Stop'

$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$work = Join-Path ([IO.Path]::GetTempPath()) "planted-$PID"
New-Item -ItemType Directory $work | Out-Null
$env:PLANTED_LOG = Join-Path $work 'loaded.txt'

@'
#include <windows.h>
BOOL WINAPI DllMain(HINSTANCE self, DWORD why, LPVOID kept) {
  if (why == DLL_PROCESS_ATTACH) {
    char log[MAX_PATH], me[MAX_PATH + 2];
    DWORD n = GetModuleFileNameA(self, me, MAX_PATH), wrote;
    if (n && GetEnvironmentVariableA("PLANTED_LOG", log, MAX_PATH)) {
      HANDLE f = CreateFileA(log, FILE_APPEND_DATA, 7, 0, OPEN_ALWAYS, 0, 0);
      me[n] = '\r'; me[n + 1] = '\n';
      if (f != INVALID_HANDLE_VALUE) { WriteFile(f, me, n + 2, &wrote, 0); CloseHandle(f); }
    }
  }
  return TRUE;
}
'@ | Set-Content -Encoding ascii (Join-Path $work 'planted.c')
@'
#include <windows.h>
int main(void) { return LoadLibraryA("vulkan-1.dll") ? 0 : 1; }
'@ | Set-Content -Encoding ascii (Join-Path $work 'open.c')

# The compiler for the programs' own architecture (x64 and x86 run here).
$pe = [IO.File]::ReadAllBytes((Join-Path $Bin 'mailcraft.exe'))
$machine = [BitConverter]::ToUInt16($pe, [BitConverter]::ToInt32($pe, 0x3C) + 4)
$arch = switch ($machine) { 0x8664 { 'x64' } 0x14C { 'x86' } default { throw "a program for machine $machine can't run here" } }
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
$setup = Join-Path $vs 'VC\Auxiliary\Build\vcvarsall.bat'
Push-Location $work
cmd /c "`"$setup`" $arch >nul && cl /nologo /LD /MT planted.c /link /OUT:planted.dll && cl /nologo /MT open.c /link /OUT:open.exe"
if ($LASTEXITCODE) { throw 'the planted library could not be built' }
Pop-Location

function Get-Loaded { if (Test-Path $env:PLANTED_LOG) { @(Get-Content $env:PLANTED_LOG | Sort-Object -Unique) } else { @() } }

# Starts <folder>\mailcraft.exe on the sample, gives it time to draw, and returns its libraries.
function Start-Window([string] $dir) {
  $said = Join-Path $work "$(Split-Path -Leaf $dir).txt"
  $p = Start-Process (Join-Path $dir 'mailcraft.exe') -ArgumentList '--sample' -WorkingDirectory $work -PassThru -RedirectStandardError $said
  Start-Sleep -Seconds 25
  $p.Refresh()
  if ($p.HasExited) {
    # (On the sample mailbox, so nothing it says is anybody's.)
    Get-Content $said -Tail 20 | ForEach-Object { Write-Host "  it said: $_" }
    throw "the window closed by itself ($($p.ExitCode)); planted libraries loaded: $((Get-Loaded) -join ', ')"
  }
  $modules = @($p.Modules | ForEach-Object { $_.FileName })
  Stop-Process -Id $p.Id -Force
  $p.WaitForExit()
  return $modules
}

function New-Copy([string] $name, [string[]] $plant) {
  $dir = Join-Path $work $name
  New-Item -ItemType Directory $dir | Out-Null
  foreach ($p in 'mailcraft.exe', 'mailcraft-cli.exe') { Copy-Item (Join-Path $Bin $p) $dir }
  foreach ($n in $plant) { Copy-Item (Join-Path $work 'planted.dll') (Join-Path $dir $n) }
  return $dir
}

# The trap works.
Copy-Item (Join-Path $work 'planted.dll') (Join-Path $work 'vulkan-1.dll')
& (Join-Path $work 'open.exe')
if (@(Get-Loaded).Count -ne 1) { throw 'a program without the protection did not load the planted library: this check proves nothing' }
Remove-Item $env:PLANTED_LOG
Write-Output 'ok a program without the protection loads the planted library'

# What the window loads when nothing is planted.
$clean = New-Copy 'clean' @()
try { $modules = Start-Window $clean } catch {
  $why = "$_"
  # Is it the list of libraries, or this computer? The same program with a manifest that has none.
  $bare = New-Copy 'bare' @()
  $xml = [xml](Get-Content -Raw (Join-Path $root 'packaging\windows\mailcraft.manifest'))
  @($xml.assembly.file) | ForEach-Object { [void]$xml.DocumentElement.RemoveChild($_) }
  $xml.Save((Join-Path $work 'bare.manifest'))
  cmd /c "`"$setup`" $arch >nul && mt -nologo -manifest `"$work\bare.manifest`" `"-outputresource:$bare\mailcraft.exe;#1`""
  if ($LASTEXITCODE) { throw "$why (and the manifest without the list could not be put in)" }
  try { [void](Start-Window $bare) } catch { throw "$why; without the manifest's list too, so this computer can't show the window" }
  throw "$why; without the manifest's list it stays open: the list breaks it"
}
$graphics = @($modules | Where-Object { $_ -match '\\(d3d12|dxgi|opengl32|vulkan-1)\.dll$' })
if (-not $graphics) { throw 'the window loaded no graphics library: it did not get far enough to try' }
Write-Output "loaded: $((@($modules | ForEach-Object { Split-Path -Leaf $_ }) | Sort-Object -Unique) -join ' ')"
Write-Output "the window loaded $($modules.Count) modules; graphics: $($graphics -join ', ')"

$listed = @(([xml](Get-Content -Raw (Join-Path $root 'packaging\windows\mailcraft.manifest'))).assembly.file | ForEach-Object { $_.name })
$seen = @($modules | Where-Object { $_ -like "$env:SystemRoot\*" } | ForEach-Object { Split-Path -Leaf $_ })
# ntdll and kernel32 are in every process before it starts, and are never looked for.
$names = @($listed + $seen | ForEach-Object { $_.ToLowerInvariant() } | Where-Object { $_ -match '\.(dll|drv)$' -and $_ -notin 'ntdll.dll', 'kernel32.dll' } | Sort-Object -Unique)

$trap = New-Copy 'trap' $names
$loaded = @()
& (Join-Path $trap 'mailcraft-cli.exe') --version
if ($LASTEXITCODE) { $loaded += "mailcraft-cli.exe did not start ($LASTEXITCODE)" }
try { $after = Start-Window $trap } catch { $after = @(); $loaded += "$_" }
$loaded += Get-Loaded
$loaded += @($after | Where-Object { $_ -like "$trap\*" -and $_ -notlike '*\mailcraft.exe' })
if ($loaded) {
  $loaded | Sort-Object -Unique | ForEach-Object { Write-Output "::error::loaded from the program's folder: $_" }
  exit 1
}
Write-Output "ok $($names.Count) planted libraries, none loaded ($arch)"
