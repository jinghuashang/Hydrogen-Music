# 从仓库根目录执行。单文件、安装版和 ZIP 内的程序必须是同一次链接的二进制。
param(
    [Parameter(Mandatory)] [string] $Version,
    [Parameter(Mandatory)] [string] $OutputDir,
    [Parameter(Mandatory)] [string] $WorkDir
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$target = 'x86_64-pc-windows-msvc'
$numeric = $Version.Replace('-preview.', '.')
$out = (New-Item -ItemType Directory -Path $OutputDir -Force).FullName
$work = (New-Item -ItemType Directory -Path $WorkDir -Force).FullName
$portable = Join-Path $out "Hydrogen.Music.$Version.exe"
$setup = Join-Path $out "Hydrogen.Music.Setup.$Version.exe"

# 把图标、文件版本和产品版本放进 PE，不需要外部资源文件。
$rc = Get-Item "${env:ProgramFiles(x86)}/Windows Kits/10/bin/*/x64/rc.exe" |
    Sort-Object FullName -Descending | Select-Object -First 1
$icon = (Resolve-Path 'src/assets/icon/icon.ico').Path.Replace('\', '/')
@"
1 ICON "$icon"
1 VERSIONINFO
 FILEVERSION $($numeric.Replace('.', ','))
 PRODUCTVERSION $($numeric.Replace('.', ','))
 FILEOS 0x40004L
 FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "ProductName", "Hydrogen Music Rust"
   VALUE "FileDescription", "Hydrogen Music"
   VALUE "FileVersion", "$Version"
   VALUE "ProductVersion", "$Version"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"@ | Set-Content -Encoding Unicode "$work/music.rc"
& $rc.FullName /nologo /fo "$work/music.res" "$work/music.rc"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
cargo rustc --locked --release --manifest-path native/Cargo.toml --target $target -p hydrogen-music --bin hydrogen-music -- -C "link-arg=$work/music.res"
Copy-Item "native/target/$target/release/hydrogen-music.exe" $portable
if ((Get-Item $portable).VersionInfo.ProductVersion -ne $Version) { throw 'Windows product version mismatch' }

$vswhere = "${env:ProgramFiles(x86)}/Microsoft Visual Studio/Installer/vswhere.exe"
$dumpbin = & $vswhere -latest -products '*' -find 'VC/Tools/MSVC/**/bin/Hostx64/x64/dumpbin.exe' | Select-Object -First 1
$imports = & $dumpbin /dependents $portable
if ($imports -match '(VCRUNTIME|MSVCP|MSVCR|CONCRT)\d+.*\.dll') { throw 'External MSVC runtime required' }

# 空目录中只放一个 EXE，验证不依赖工作区和同目录的 DLL。
$isolated = (New-Item -ItemType Directory -Path "$work/portable").FullName
Copy-Item $portable "$isolated/Hydrogen Music.exe"
$scan = Start-Process "$isolated/Hydrogen Music.exe" -ArgumentList 'scan', '.' -WorkingDirectory $isolated `
    -RedirectStandardOutput "$work/scan.json" -Wait -PassThru
if ($scan.ExitCode -ne 0 -or (Get-Content -Raw "$work/scan.json").Trim() -ne '[]') { throw 'Standalone scan failed' }
Compress-Archive -Path "$isolated/Hydrogen Music.exe", 'LICENSE', 'native/hydrogen/assets/*-OFL.txt' `
    -DestinationPath "$out/Hydrogen.Music-$Version-win.zip"

$archive = "$work/nsis.zip"
Invoke-WebRequest 'https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.13/nsis-3.13.zip' -OutFile $archive
if ((Get-FileHash $archive).Hash -ne 'ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8') {
    throw 'NSIS package checksum mismatch'
}
Expand-Archive $archive "$work/nsis"
& "$work/nsis/nsis-3.13/makensis.exe" /V2 "/DVERSION=$Version" "/DNUMERIC_VERSION=$numeric" "/DPORTABLE=$portable" "/DSETUP=$setup" "$PSScriptRoot/windows.nsi"
