# Satak v0.0.1

Satak (Star Trail Astrophotography Kit) is a standalone Rust CLI for combining a sequence of photographs into a star-trail image. The primary input formats are **JPEG/JPG, TIFF, and DNG**. DNG support uses a pure-Rust RAW decoder and a basic Bayer-to-RGB conversion; it does not attempt full camera-grade RAW development.

## Build

On Ubuntu with Rust and Cargo installed, run this from the project directory:

```sh
cargo build --release
```

For an x86-64 Ubuntu/Linux release from an x86-64 host, the executable is `target/release/satak`. For ARM64 builds, build natively on ARM64 or configure an appropriate cross-linker. The GitHub Actions workflow builds and tests both `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu` on native Ubuntu runners and uploads architecture-named binaries as run artifacts. The workflow runs on pushes, pull requests, and manual dispatch; binaries are kept out of the source repository.

## Usage

### Stack photos into a star-trail image

Pass one or more image files, directories, or supported archives. A directory is scanned recursively. You can mix direct files and directories:

```sh
./target/release/satak stack ./photos -o ./star-trails.tif
./target/release/satak stack ./IMG_0001.DNG ./IMG_0002.DNG ./IMG_0003.DNG -o ./star-trails.jpg
./target/release/satak stack ./jpg-sequence ./tiff-sequence ./raw-sequence -o ./combined.tif
```

Satak sorts all discovered frame keys naturally and case-insensitively. For example, `frame_2.jpg` is processed before `frame_10.jpg`. Supported image extensions are case-insensitive. You can pass ZIP and 7z files explicitly; archives discovered inside a scanned directory are ignored. Archive files are not extracted using their embedded paths. Members are staged in a scoped temporary directory and removed when Satak exits.

The default `lighten` mode retains the brightest value seen at each pixel. For a fading comet effect, use `--mode comet` and adjust `--decay`:

```sh
./target/release/satak stack ./photos -o ./comet.jpg --mode comet --decay 0.95 --quality 95
```

`--decay` must be in `(0, 1]`. JPEG quality must be from 1 to 100 and only affects JPEG output. TIFF output is encoded as 16-bit RGB. JPEG, PNG, WebP, and BMP output are 8-bit RGB. Supported output extensions are `.jpg`, `.jpeg`, `.tif`, `.tiff`, `.png`, `.webp`, and `.bmp`.

If some individual frames are corrupt or have different dimensions, Satak normally stops and reports the source. Add `--skip-errors` to warn and skip decode failures or mismatched frames. It still stops on critical archive, output, or allocation errors. An output directory is created if necessary.

For encrypted archives, provide `--password <PASSWORD>`. Avoid putting sensitive passwords in shell history when possible.

### Generate synthetic test frames

`test-gen` creates numbered PNG frames with a dark sky, synthetic stars, and a mountain silhouette:

```sh
./target/release/satak test-gen --out-dir ./test_frames --frames 30 --width 1280 --height 720
./target/release/satak stack ./test_frames -o ./test-trails.tif
```

Defaults are 30 frames at 1280x720 in `./test_frames`. This generator is for trying the workflow, not for calibrating image quality.

### Get command help

```sh
./target/release/satak --help
./target/release/satak stack --help
./target/release/satak test-gen --help
```

## DNG support and limitations

DNG files are decoded with `rawloader`, which documents support for Adobe DNG files implementing the parts of the DNG specification used by supported cameras and Adobe DNG Converter. Not every DNG variant or compression method is guaranteed to work. A decoder error includes the DNG path and advises checking the file and variant.

For single-channel 2x2 Bayer DNG data, Satak applies black/white-level normalization, uses the file's white-balance coefficients, performs local interpolation, and applies the camera-to-XYZ matrix supplied in the DNG before conversion to linear sRGB primaries. The stack output uses a gentle soft shoulder only above a highlight knee; black and lower shadow values are left unchanged, and bright star pixels roll off smoothly instead of being abruptly clamped to white. This is intended to retain highlight detail without lifting the sky or foreground. The RAW conversion is still basic. It does **not** apply full DNG profiles, advanced demosaicing, tone curves, lens corrections, or all metadata orientation/crop operations. The result may look different from a camera manufacturer's RAW converter. Non-2x2 CFA layouts and unsupported component counts are rejected with an explanation. Other camera-specific RAW extensions such as CR3, NEF, ARW, and RAF are not enabled as input formats in v0.0.1. Converting those formats to a compatible DNG may work only if the resulting DNG variant is supported by the decoder.

Standard non-RAW PNG, WebP, and BMP inputs are also accepted, but JPEG/JPG, TIFF, and DNG are the primary photographic inputs for this release. Corrupt files, unsupported DNG variants, and mismatched image dimensions produce errors identifying the source; `--skip-errors` can skip individual decode or dimension errors.

## Memory, portability, and safety

The stacker keeps a floating-point RGB accumulator, one decoded input frame, and conversion buffers. DNG decoding additionally holds the RAW samples and RGB frame during conversion, so high-resolution DNGs can require substantial memory. Allocation failures are reported where allocation can be checked; reduce image dimensions or process fewer/lower-resolution frames if memory is limited.

Folders are scanned without following symlinks. Hidden paths, `__MACOSX`, AppleDouble files, zero-byte entries, `Thumbs.db`, and `desktop.ini` are ignored. Folder-contained archives are not recursively opened. Temporary archive files use generated flat names to avoid path traversal.

The dependencies are pure Rust implementations; no C/C++ `-sys` crate is directly selected. Direct dependencies include `clap`, `anyhow`, `walkdir`, `natord`, `indicatif`, `image`, `rawloader`, `zip`, `sevenz-rust2`, and `tempfile`. `rawloader` declares LGPL-2.1 licensing; review its license obligations before redistributing Satak binaries. The remaining dependency license details are available from the package metadata. The Satak package declares `MIT OR Apache-2.0`.

Cross-compilation to Windows, macOS, and Android remains a future goal and is not verified for this milestone. Temporary storage, path handling, and archive/image dependencies should be checked on each target.

## Tests

Run the automated unit tests with:

```sh
cargo test
cargo test --release
```

The tests do not require private photographs. Also verify your own DNG files locally, since DNG coverage depends on the camera's encoding and metadata variant.

## Troubleshooting

- **DNG decode error:** confirm the file opens in a RAW-aware application and that it is a DNG variant supported by `rawloader`. Export or convert it to a conventional DNG if possible, or use a TIFF/JPEG rendering from your RAW workflow.
- **Unsupported CFA message:** v0.0.1 only converts 2x2 Bayer RAW data; other CFA layouts need a future decoder/rendering improvement.
- **Dimension mismatch:** all frames in one stack must have matching dimensions. Use `--skip-errors` only if dropping frames is acceptable.
- **Memory or temporary-disk error:** reduce image resolution or frame count, ensure the output and current directories are writable, and check available disk space for archive staging.
- **Rust dependency/compiler error:** update the stable Rust toolchain and retry `cargo build --release`.
