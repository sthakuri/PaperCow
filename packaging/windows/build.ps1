<#
Makes the MSIX package for the Microsoft Store. Needs Rust and the Windows SDK.
Name, Publisher and PublisherName must be exactly what Partner Center shows
under Product management > Product identity. The package is not signed: the
Store signs it, and Windows won't install it from anywhere else.
#>
param(
    [string]$Name = 'PaperCow.PaperCow',
    [string]$Publisher = 'CN=1F74198D-DA84-48AC-979D-3F24053BC7D0',
    [string]$PublisherName = 'PaperCow',
    # A file with the licenses of the libraries used, to put in the package
    [Parameter(Mandatory)][string]$Licenses,
    # Where to put the package; target\msix when left out
    [string]$Out
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
if (-not $Out) { $Out = "$root\target\msix" }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
function Assert-Ok($what) { if ($LASTEXITCODE -ne 0) { throw "$what failed ($LASTEXITCODE)" } }

# The Store wants four numbers, the first not 0 and the last 0. PaperCow 0.1.0 becomes 1.1.0.0, and 1.0.0 becomes 2.0.0.0.
if ((Get-Content "$root\Cargo.toml" -Raw) -notmatch '(?m)^version = "(\d+)\.(\d+)\.(\d+)"') { throw 'No version in Cargo.toml' }
$version = "$([int]$Matches[1] + 1).$($Matches[2]).$($Matches[3]).0"

$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $sdk) { throw 'The Windows SDK (makeappx.exe) was not found' }

# Needs no Visual C++ runtime, and leaves this computer's folders out of the program.
$sep = [string][char]0x1f
$env:CARGO_ENCODED_RUSTFLAGS = @('-Ctarget-feature=+crt-static', "--remap-path-prefix=$env:USERPROFILE\.cargo=cargo",
    "--remap-path-prefix=$env:USERPROFILE\.rustup=rustup", "--remap-path-prefix=$root=papercow") -join $sep
try {
    cargo build --release --locked --manifest-path "$root\Cargo.toml" --target-dir "$Out\build"
    Assert-Ok 'cargo build'
} finally { Remove-Item Env:CARGO_ENCODED_RUSTFLAGS }

$app = "$Out\app"
if (Test-Path $app) { Remove-Item -Recurse -Force $app }
New-Item -ItemType Directory $app | Out-Null

# C libraries still hold the user name in their paths. Overwrite it with as many other letters.
$latin = [Text.Encoding]::GetEncoding(28591)
$exe = $latin.GetString([IO.File]::ReadAllBytes("$Out\build\release\papercow.exe"))
$size = $exe.Length
$user = Split-Path $env:USERPROFILE -Leaf
$wide = { param($s) ($s.ToCharArray() -join "`0") + "`0" }
$exe = [regex]::Replace($exe, '(?i)(Users[\\/]{1,2})' + [regex]::Escape($user), ('$1' + 'x' * $user.Length))
$exe = [regex]::Replace($exe, '(?i)(' + [regex]::Escape((& $wide 'Users')) + '(?:[\\/]\x00){1,2})' + [regex]::Escape((& $wide $user)), ('$1' + (& $wide ('x' * $user.Length))))
if ($exe.Length -ne $size) { throw 'Cleaning changed the size of the program' }
[IO.File]::WriteAllBytes("$app\papercow.exe", $latin.GetBytes($exe))

Copy-Item -Recurse "$PSScriptRoot\Assets" $app
Copy-Item "$root\LICENSE" $app
Copy-Item $Licenses "$app\THIRD-PARTY-LICENSES.txt"
$x = { param($s) [Security.SecurityElement]::Escape($s) }
$manifest = [IO.File]::ReadAllText("$PSScriptRoot\AppxManifest.xml").Replace('@NAME@', (& $x $Name)).Replace('@PUBLISHER@', (& $x $Publisher)).Replace('@PUBLISHERNAME@', (& $x $PublisherName)).Replace('@VERSION@', $version)
[IO.File]::WriteAllText("$app\AppxManifest.xml", $manifest)

# The index that lets Windows choose among the icon sizes
& "$($sdk.DirectoryName)\makepri.exe" createconfig /cf "$Out\priconfig.xml" /dq en-US /o | Out-Null; Assert-Ok 'makepri createconfig'
& "$($sdk.DirectoryName)\makepri.exe" new /pr $app /cf "$Out\priconfig.xml" /mn "$app\AppxManifest.xml" /of "$app\resources.pri" /o | Out-Null; Assert-Ok 'makepri new'

$file = "$Out\PaperCow-$version-x64.msix"
& $sdk.FullName pack /d $app /p $file /o | Out-Null; Assert-Ok 'makeappx'
Get-Item $file | Select-Object FullName, Length
