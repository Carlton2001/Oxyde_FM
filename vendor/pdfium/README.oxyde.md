# PDFium

Windows renders PDF pages and reads their text with PDFium, the engine of Chrome, from the prebuilt `pdfium-win-x64.tgz` of [bblanchon/pdfium-binaries](https://github.com/bblanchon/pdfium-binaries) (no V8, no XFA). Nothing here is compiled, and only this file is tracked.

`scripts/fetch-pdfium.ps1` downloads the pinned build, checks the archive's and the library's SHA-256, then keeps `pdfium.dll`, `VERSION` and the `licenses/` of PDFium and its bundled libraries in this folder. Run it once online; `-Offline` only checks the copy kept here. `build.rs` copies `pdfium.dll` next to the executables of each build, and the distribution ships it with its licenses in `licenses/pdfium/`.

PDFium is BSD-3-Clause and Apache-2.0; its bundled libraries are under permissive licenses compatible with the GPL-3.0. Sources: [pdfium.googlesource.com](https://pdfium.googlesource.com/pdfium/), branch `chromium/<build>` of `VERSION`.

Bump the build at each release: change `$build` and both hashes in the script.
