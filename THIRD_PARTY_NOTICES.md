# Third-party notices

## mpv (bundled)

Lynx bundles the mpv media player (`mpv.exe`, `mpv.com`, `vulkan-1.dll`).
mpv is free software licensed under the GNU General Public License,
version 2 or later (GPLv2+).

- Upstream source: https://github.com/mpv-player/mpv
- Bundled build: the mpv CI MSVC build (winget package `mpv-player.mpv-CI.MSVC`)
- License text: [`installer/mpv/GPL-2.0.txt`](installer/mpv/GPL-2.0.txt)
- Copyright: [`installer/mpv/COPYRIGHT.txt`](installer/mpv/COPYRIGHT.txt)
- Source offer: [`installer/mpv/SOURCE-OFFER.txt`](installer/mpv/SOURCE-OFFER.txt)

If you redistribute an installer that contains these mpv binaries, GPLv2
requires you to make the corresponding source code available as well. You can
include the mpv source at the matching version or provide the written offer in
`SOURCE-OFFER.txt` (valid for three years). The upstream source is linked above.

## Microsoft Visual C++ runtime (app-local)

`installer/mpv/MSVCP140*.dll` and `VCRUNTIME140*.dll` are redistributable
components of the Microsoft Visual C++ Redistributable, included so the bundled
mpv can run on machines without the system-wide redistributable.

## Lynx

Lynx's own source code is separate from mpv and is not relicensed by it. Add a
`LICENSE` file for your preferred terms (MIT or Apache-2.0 are common
permissive choices; GPLv2+ if you want copyleft).
