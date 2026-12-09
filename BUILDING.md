# Building Lynx

## Prerequisites

- Rust (MSVC toolchain)
- Inno Setup 6 (for the installer)
- mpv (for playback; the installer bundles it)

## App

```powershell
cargo build --release
```

The output is `target\release\Lynx.exe`.

## Installer

The repository does not commit the 66 MB mpv binary. Stage it first:

```powershell
powershell -ExecutionPolicy Bypass -File tools\fetch-mpv.ps1
```

Then compile the installer:

```powershell
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" installer\lynx.iss
```

The result is `dist\Lynx-0.1.0-Setup.exe`.

## Icon (optional)

```powershell
py -m pip install --user pillow
py tools\gen_icon.py
```

## Signing (optional)

For distribution, use a CA-issued code-signing certificate or Azure Trusted
Signing. A self-signed certificate works only on machines where you install it
into `Trusted Root Certification Authorities`.
