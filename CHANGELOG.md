# Changelog

All notable changes to this project will be documented in this file.

Format based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
This project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.7.1] - 2026-12-28

### Added

- An update notice on the home screen and in Settings when a newer release is published on GitHub, with a link to the release page. A setting turns the startup check off.
- Discover has a full-width series page with a scrollable chapter list, a scanlator group filter, **Select missing**, and markers for chapters already on disk.
- Extension search tolerates abbreviations and typos.
- **Retry failed** downloads only the chapters that did not arrive.

### Changed

- Discover is split into Search, Extensions and Server tabs. Search results no longer share the page with the chapter list.
- When a source limits requests, a chapter download pauses, shows when it continues, and resumes by itself.

### Fixed

- One failed chapter no longer stops the whole download. The remaining chapters are fetched and each failed one is listed with its reason.
- Download errors state the cause, such as a source limit, instead of a JSON parsing error.
- Chapters of a series could not be scrolled to when the cover was tall.
- Quitting Thasia on macOS left Suwayomi-Server running, and the next start then failed with a timeout.
- Chapters without a volume number are no longer put into volume 1. Downloads store them as `Chapter 153` instead of `001-153`, and the convert wizard groups them into a volume after the last known one. Folders from older versions still count as downloaded, and are renamed when their chapters are selected for download again.
- Chapters that loaded late could replace those of a series opened afterwards.

## [0.7.0] - 2026-12-19

### Added

- **Native desktop app** built with GPUI (`crates/thasia-app`), replacing the Tauri + Svelte interface. It has the convert wizard, Discover and settings, with light and dark palettes derived from the app avatar.
- A shared `thasia-runtime` crate that runs conversion and discovery for both apps.
- Installers built with cargo-packager (app and DMG on macOS; NSIS, deb and AppImage targets for Windows and Linux), plus a `justfile` as the entry point for checks, runs and packaging.
- Conversion: ComicInfo metadata in CBZ output (series, number, volume, manga reading direction, front cover), skipping outputs that already exist, retrying only the unfinished volumes, and a confirmation before cancelling.
- Conversion progress lists every planned volume and page count when the run starts and shows elapsed time.
- Scanning shows extraction progress, can be cancelled, and warns when duplicate chapter folders are merged.
- Discover skips chapters already on disk, can cancel downloads, opens the output folder and starts a conversion from finished downloads.
- Logs rotate under the app data directory.
- Outbound HTTPS offers hybrid post-quantum key exchange (`X25519MLKEM768`) first, pinned by regression tests.

### Changed

- WebP is the default image format for new settings.
- Archive extraction runs in parallel.
- Cancelling a conversion stops within about a second and a half instead of waiting for in-flight pages.

### Fixed

- A cancelled volume no longer leaves a temporary file in the output folder.
- Output files follow the user's umask instead of being readable only by the owner.
- The ComicInfo series name no longer includes the volume suffix from the file name.
- The cover badge in the page editor is readable over thumbnails.
- Typing a new page count into a volume's size field replaces the old value.

### Removed

- The Tauri + Svelte app, its JavaScript tooling and the `tauri` feature of the core crates.

## [0.6.1] - 2026-12-07

### Changed

- Discovery now configures Suwayomi extension stores instead of legacy extension repositories. Both Mihon Extension Store formats, `index.pb` and `index.json`, are supported, and the default Keiyoushi store is `https://github.com/keiyoushi/extensions/raw/repo/index.pb`.
- Extension listing, installation, and removal use Suwayomi's GraphQL extension API instead of the legacy REST endpoints.

### Fixed

- Suwayomi-Server v2.4 and newer now load the configured extensions again. Thasia previously wrote the removed `extensionRepos` setting, which left the server with no extension stores.
- Saved Keiyoushi `index.min.json` repositories are migrated to the current store automatically, and adding a legacy `index.min.json` URL now shows an explanation instead of silently yielding no extensions.

## [0.6.0] - 2026-07-15

### Added

- AVIF quality profiles for high detail, balanced output, and compact files. High detail is the default and uses the requested higher-quality encoding tiers.
- A final action to open the output folder after a conversion writes at least one volume.

### Changed

- Conversion results now distinguish completed, partially failed, and cancelled runs instead of treating every command return as success.
- CBZ, EPUB, and raw outputs are built in a staging location and only replace an existing volume after packaging succeeds.
- The review page now shows the complete transform pipeline and the selected AVIF quality profile.
- Encoding controls now separate core output settings from optional transforms, keep advanced processing collapsed when unused, and summarize enabled transforms at a glance.
- Review and conversion screens now present image, package, pipeline, progress, and result details with clearer Anasthasia panels, cards, and status badges.
- Discovery, page-editing, and settings screens now use shared Anasthasia empty states, interactive cards, field rows, path displays, and segmented controls for more consistent feedback and spacing.
- The frontend toolchain now uses Vite 8, Tailwind CSS 4.3, TypeScript 6, and current Svelte tooling; matching Tauri JavaScript and Rust packages are pinned to identical versions.
- Suwayomi updates stage and verify a complete replacement before swapping out the installed server.

### Fixed

- Split spreads now preserve both halves in reading order without overwriting a page or reporting progress beyond the source-page count.
- Fetch and directory traversal failures are reported instead of silently producing incomplete volumes.
- Cancelling a conversion discards the in-progress volume while keeping volumes that were already committed.
- Linear-light resizing no longer applies the color transfer curve to transparent alpha values.
- AVIF conversion now preserves transparent alpha instead of flattening it to RGB.
- Existing raw output directories no longer retain stale pages from an older conversion.
- ComicInfo metadata no longer invents a language, and its front-cover page index is valid.
- Updated Tailwind tooling no longer triggers Node's deprecated `module.register()` warning during builds.
- Review panels no longer shrink and clip their contents when the conversion summary is taller than the available window.

## [0.5.0] - 2026-07-02

### Changed

- **Stronger AVIF compression** — adaptive quality tiers now use 58/54/50/46/42 and rav1e speed levels 4/3/2/1/1. Encoding takes longer, especially for large pages, in exchange for materially smaller files.
- **Monochrome AVIF tuning** — grayscale pages now reduce quality by 8 points and line art by 12 points, with encoder effort increased down to speed 1.
- **Anasthasia 0.2 migration** — UI components, namespaced flavour tokens, theme state, keyboard registration, and the optional keyboard entrypoint now use the breaking 0.2 API.
- **Settings controls** — the default output path and its actions now use Anasthasia's PathDisplay, IconButton, and Button components for consistent layout and interaction states.

### Fixed

- **Large monochrome AVIF size regression** — removed the old quality-55 floor that could raise large grayscale and line-art pages above their color quality tier instead of compressing them harder.
- **Control accessibility** — progress bars, segmented controls, and icon-only toggles now expose explicit accessible names.

## [0.4.2] - 2026-06-20

### Changed

- **Bilateral filter** — range weights are now precomputed into a 511-entry lookup table, eliminating `exp()` from the innermost pixel loop. Moire reduction is significantly faster at equivalent quality.
- **Tone cleanup** — smoothstep mapping is now precomputed into a 256-entry lookup table per image instead of running floating-point math per pixel.
- **Color enhancement** — sRGB-to-linear expansion for Oklab conversion is now precomputed into a 256-entry lookup table, replacing three `powf(2.4)` calls per pixel on color pages.
- **Bilateral filter raw access** — neighbor luma is now computed directly from the raw byte slice already in cache, removing the redundant `get_pixel` abstraction call per neighbor.
- **Auto-crop allocation** — grayscale images now borrow the existing luma buffer for crop detection instead of always allocating a converted copy.
- **Image tone classification** — tone is now classified once per image in the transform pipeline and passed through to the encoder, eliminating two redundant sampling passes per conversion.
- **WebP compression effort** — encoder method raised from default (4) to maximum (6) for smaller output at the same quality setting. Thread-level set to 0 to prevent libwebp competing with Rayon for cores.
- **AVIF encoder speed** — large-image tier lowered from speed 6 to 5, huge-image tier from 6 to 4 for meaningfully smaller files. Grayscale images additionally benefit from one extra effort level via the existing speed-subtract logic (floor removed).

### Fixed

- **Filename sanitization** — improved handling of special characters in filenames to prevent encoding issues.

## [0.4.1] - 2026-06-10

### Added

- **Double-page spread splitter** — manga with facing pages can now be split into individual pages with configurable LTR/RTL reading direction handling.
- **Auto-crop whitespace transform** — scan borders and surrounding whitespace can now be automatically cropped with configurable padding around the content.
- **Bilateral filter for noise reduction** — optional moire pattern and screentone reduction before scaling for improved output on heavily screened source material.
- **Floyd-Steinberg dithering** — 16-level grayscale quantization for e-ink output with ordered dithering.

### Changed

- **Tone clamping smoothing** — binary near-white/near-black tone clamping replaced with smoothstep Hermite interpolation for smoother tonal transitions.
- **Color saturation** — replaced luma-based saturation with perceptually uniform Oklab chroma scaling for more accurate color balance.
- **Image scaling** — now uses Lanczos3 scaling in linear light to preserve thin-line brightness and detail.
- **Gamma conversion optimization** — replaced allocation-heavy gamma conversion with in-place LUT-based passes for improved memory efficiency.
- **Pipeline module structure** — internal pipeline and transform stages split into focused submodules (~300 lines/file) for better maintainability.

## [0.4.0] - 2026-06-08

### Added

- **Conversion observability** — conversion progress now carries live elapsed time, throughput, estimated remaining time, byte counters, passthrough/encoded page counts, and aggregate fetch/decode/transform/encode timings for the final result view.
- **Pipeline review contract** — the backend now exposes an ordered pipeline plan with active/skipped stages, transform metadata, page counts, and volume counts so the review page can render the conversion pipeline without guessing backend behavior.
- **Optional image enhancement transforms** — conversion can now apply deterministic color enhancement for washed-out color scans and mild sharpening for soft pages. Both are off by default, disable passthrough when enabled, and are exposed in wizard/settings defaults.
- **Memory-mapped local image reads** — large local source images can now be decoded from read-only memory maps during re-encode jobs, reducing compressed-input copies before the decode stage.
- **Conversion result outputs** — completed conversions now report the generated volume paths in the final result view and completion event.

### Changed

- Optional pixel transforms now run after max-width downscaling so expensive cleanup, enhancement, and sharpening work on fewer pixels when resizing is enabled.
- Internal conversion code now uses concrete pipeline/result types, shared wizard payload builders, focused pipeline-plan modules, and typed `thiserror` conversion errors instead of passing opaque tuples and string errors through the backend.
- Platform-specific local file-read hints are grouped behind a source-local platform module, making future OS-specific read/mmap tuning easier to isolate.

### Removed

- Removed unused no-cancel pipeline entry points, an unused CBZ extraction helper, and an unused Suwayomi manager accessor.

## [0.3.0] - 2026-05-30

### Added

- **Forced re-encode path** — matching AVIF/WebP inputs pass through by default, but the app can now force a full decode, transform, and encode pass when smaller normalized output is preferred.
- **Mandatory native AVIF decode** — AVIF input decoding now uses `avif-decode`, allowing forced AVIF re-encode instead of instantly failing on AVIF sources the `image` crate cannot decode.
- **Optional clean scan tones transform** — grayscale and line-art pages can normalize near-white paper to pure white and near-black ink to pure black without cropping or changing page geometry.
- **Modular transform pipeline** — decoding, default transforms, optional transforms, resizing, and encoding are now explicit stages, making future filters and metadata cleanup easier to add.
- **Page editor hover preview** — hovering a page tile for a short dwell opens a larger inspect preview with page metadata, making tall manhua pages and mid-volume ads easier to identify without changing the grid workflow.
- **Release changelog automation** — the publish workflow validates the requested tag against the workspace version and uses the matching `CHANGELOG.md` section as release notes.

### Changed

- **Conversion pipeline throughput** — packaging now receives processed pages in deterministic order while conversion stays parallel, with bounded in-flight image work to avoid runaway memory use on large jobs.
- **Archive and output safety** — archive extraction and generated filenames are sanitized more aggressively, including CBZ ComicInfo XML escaping and safer custom image paths.
- **CBZ packaging** — already-compressed image formats are stored directly instead of being ZIP-deflated again, saving CPU without increasing output size.
- **Large-volume page editor performance** — the page review grid now virtualizes visible tiles, uses async image decoding, shows loading placeholders, and suppresses hover previews while scrolling, avoiding thousands of mounted thumbnails on 2,000+ page inputs.
- **Build requirements** — CMake is now required for development and release builds because AVIF decoding is bundled at compile time.
- **Release builds** — CI installs CMake and platform link tooling needed by the Rust/Tauri build.
- **macOS release builds** — v0.3.0 now publishes Apple Silicon macOS artifacts only; Intel macOS is skipped because the bundled AVIF decoder's `libaom` CMake build currently fails against NASM 3 during x86 builds.
- **Codec acceleration** — image processing now enables the `image` crate's NASM acceleration hook for AVIF assembly paths while keeping release artifacts CPU-generic for broad compatibility.

### Fixed

- AVIF inputs no longer fail immediately when force re-encoding is enabled.
- Large conversions are less likely to fail from queued raw-image buffers piling up faster than the encoder and packager can consume them.
- Page review no longer tries to load every active-volume thumbnail at once, reducing frontend lag, RAM spikes, resize stalls, and blank/black thumbnail states on very large inputs.
- Cancelled Tauri conversions stop the pipeline more reliably instead of continuing background work unnecessarily.

### Removed

- Removed the headless CLI crate and release artifacts. Thasia 0.3.0 is GUI/Tauri-first.
- Removed Intel macOS release artifacts from the publish matrix for v0.3.0.

## [0.2.0] - 2026-05-28

### Added

- **Direct manga downloads** — integrated Suwayomi support for discovering sources, searching manga, downloading chapters, and feeding downloaded pages into Thasia's conversion flow.
- **Suwayomi management** — app-side controls for installing, updating, starting, stopping, and restarting the bundled Suwayomi server.
- **Download workspace settings** — configurable download directory and source repository management for the discover/download view.
- **Tauri release workflow** — automated multi-platform desktop builds for Windows, Linux, Intel macOS, and Apple Silicon macOS.

### Changed

- Expanded the app from a local-file converter into an end-to-end manga download and conversion workflow.
- Improved settings persistence for conversion defaults and download/server preferences.
- Reworked parts of the UI for a more consistent and intuitive experience across the app.

## [0.1.0] - 2026-05-27

### Added

- **Initial Thasia release** — Tauri v2 + Svelte 5 desktop app backed by a Rust workspace.
- **Local source import** — process manga folders, ZIP files, and CBZ archives.
- **Parsing engine** — detects volumes, chapters, covers, and page ordering from common manga folder and filename patterns.
- **Visual conversion wizard** — source selection, destination setup, format selection, volume grouping, page review, and conversion progress.
- **Page editor** — reorder pages, exclude unwanted pages, insert custom images, and adjust output volumes before conversion.
- **Parallel image conversion** — Rayon-backed AVIF/WebP encoding with grayscale detection and optional max-width downscaling.
- **Output packaging** — CBZ, EPUB 3 fixed-layout, and raw directory output.
- **Themes and keyboard hints** — light/dark themes, shortcut hint bar, and keyboard-friendly navigation.
