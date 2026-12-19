<div align="center">

<img src=".github/assets/icon.png" width="128" height="128" alt="Thasia app icon" />

# Thasia

**A cross-platform manga converter and processor**

Organize, edit, optimize, and package image collections as CBZ, EPUB, or plain directories.

[![License](https://img.shields.io/badge/license-BSD%203-blue.svg)](LICENSE)
[![Version](https://img.shields.io/github/v/release/LuMiSxh/Thasia)](https://github.com/LuMiSxh/Thasia/releases)

[Overview](#overview) • [Features](#features) • [Installation](#installation) • [Quick Start](#quick-start) • [Development](#development)

<br />

<img src=".github/assets/App-Landing-Dark.png" width="100%" alt="Thasia landing screen" />

</div>

---

## Overview

Thasia turns folders, ZIP files, and CBZ archives into organized manga volumes. It detects chapters and volumes, lets you correct the result visually, and processes images in parallel before writing CBZ, fixed-layout EPUB 3, or a flat output directory.

It is the Rust successor to the archived [Palaxy](https://github.com/LuMiSxh/Palaxy) project.

## Features

- **Automatic structure detection:** Recognizes common volume, chapter, and page naming patterns, including nested folders and HakuNeko-style paths.
- **Archive input:** Opens `.zip` and `.cbz` files without requiring manual extraction.
- **Visual page editor:** Reorder or remove pages, choose a cover, and adjust volume boundaries before export.
- **Image processing:** Keep originals or re-encode to WebP or AVIF, optionally resize oversized pages, and use grayscale-aware settings for black-and-white material.
- **Parallel conversion:** Parsing and image processing use the available CPU cores.
- **Multiple outputs:** Write CBZ, fixed-layout EPUB 3 with LTR/RTL support, or numbered directories.
- **Suwayomi integration:** Search and download through a locally managed Suwayomi Server, then import the result directly into the conversion workflow.

<p align="center">
  <img src=".github/assets/App-Landing-Light.png" width="49%" alt="Thasia light theme" />
  <img src=".github/assets/App-Pipeline-Filter.png" width="49%" alt="Thasia page editor" />
</p>

## Installation

Download the package for your platform from [GitHub Releases](https://github.com/LuMiSxh/Thasia/releases):

- Windows 10+: `.msi` or setup executable
- macOS 11+: Intel or Apple Silicon `.dmg`
- Linux: `.AppImage`, `.deb`, or `.rpm`

Image conversion needs temporary disk space roughly equal to the imported material. AVIF encoding benefits from at least 4 GB of RAM.

## Quick Start

1. Drop a folder, ZIP, or CBZ into Thasia and choose an output directory.
2. Select CBZ, EPUB, or raw-directory output and choose Original, WebP, or AVIF encoding.
3. Review the detected chapters and volumes; adjust boundaries when needed.
4. Reorder, remove, or replace pages in the visual editor, then start the conversion.

<p align="center">
  <img src=".github/assets/App-Pipeline-Formats.png" width="49%" alt="Thasia encoding options" />
  <img src=".github/assets/App-Pipeline-Packaging.png" width="49%" alt="Thasia packaging and bundling options" />
</p>

<p align="center">
  <img src=".github/assets/App-Pipeline-Volume.png" width="49%" alt="Thasia volume assignment" />
</p>

## Development

Thasia is a Rust workspace; the app is a native GPUI application in `crates/thasia-app`. Development requires Rust, [just](https://github.com/casey/just), CMake and NASM (AVIF), `lld` on Linux, and [uv](https://docs.astral.sh/uv/) for the script checks.

```sh
git clone https://github.com/LuMiSxh/Thasia.git
cd Thasia
just run      # debug build of the app
just check    # fmt, clippy, tests, machete, script lint
just package  # installers via cargo-packager
```

## License

Thasia is licensed under the [BSD 3-Clause License](LICENSE).
