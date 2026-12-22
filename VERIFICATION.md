# Verification log

Each claim below is something nvscope derived from the driver packages alone, then checked against a source outside this repository. Where the two disagree, that is recorded too.

## Check 1 — Pascal loses support after the 580 branch  ·  MATCH

**nvscope says:** `GeForce GTX 1080 [10DE:1B80]` and `GTX 1080 Ti [10DE:1B06]` — Linux: 13/15 indexed releases, first `460.91.03`, last `580.196.11`, **dropped at `590.48.01`**.

**Independent source:** NVIDIA, *Support timeframes for Unix legacy GPU releases* (nvidia.custhelp.com answer 3142, updated 2026-01-14): "The Linux 580.* legacy driver series is the last to support GMxxx ('Maxwell'), GPxxx ('Pascal'), and GVxxx ('Volta') GPUs."

GP104 is a Pascal part. nvscope never reads this article; it derives the same boundary from the packages.

## Check 2 — Kepler loses support after the 470 branch  ·  MATCH

**nvscope says:** `GeForce GTX 780 [10DE:1004]` — Linux: 3/15 indexed releases, last `470.256.02`, **dropped at `495.46`**. The same release (495.46) drops 79 devices, mostly GKxxx parts (GT 640, GTX 650, GT 730/740, Quadro K-series).

**Independent source:** the same NVIDIA article: "The Linux 470.* legacy driver series is the last to support GKxxx ('Kepler') GPUs."

GK110 is Kepler. The boundary nvscope computes from `supported-gpus.json` matches.

## Check 3 — the newest indexed card family appears exactly when it launched  ·  MATCH

**nvscope says:** `GeForce RTX 5090 [10DE:2B85]` first appears in Linux `570.86.16` (package date 2025-01-27) and is present in every indexed release after it.

**Independent source:** Phoronix, *NVIDIA 570.86.16 Beta Linux Driver Published With GeForce RTX 5080 / RTX 5090 Support* (30 January 2025), https://www.phoronix.com/news/NVIDIA-570.86.16-Linux-Driver — "The NVIDIA 570.86.16 beta Linux driver was just published in time for the GeForce RTX 5080 and RTX 5090 graphics cards hitting store shelves this morning." 

**Result:** the first release nvscope finds the device in is the launch driver, not an earlier or later one. (nvscope's date for that package is the HTTP `Last-Modified`, 2025-01-27; the public announcement is 30 January 2025.)

## A disagreement worth knowing about

`supported-gpus.json` lists far more devices than the release actually drives. A chip may carry a `legacybranch` field (for example `"580.xx"`), which means the device is only handled by that older branch. Read naively, the file says a GTX 1080 is "present" in 620.85.02.

nvscope excludes entries carrying a `legacybranch`, which is why it reports the GTX 1080 as dropped at 590.48.01 rather than supported forever. **This is an interpretation, not something NVIDIA states in the file**, and it is the single rule that changes results the most. It is also what makes Checks 1 and 2 match.

## Still unverified

- **NVML path** (`nvscope vram`): written against the documented NVML ABI, never executed — the build machine has no NVIDIA GPU and no NVML library. On a machine without NVML it prints that it is unavailable; that is the only behaviour that was exercised.
- **Windows index depth**: 5 releases (472.12, 526.47, 536.23, 551.23, 580.88). No 2026 Windows package is indexed, so "still supported" on Windows means "still supported in 580.88".
- **Windows support** is read from `.inf` device lists, i.e. the device IDs the package installs a driver for. `SUBSYS`-specific entries and OEM lockdown are not modelled.
- The Windows binaries were cross-compiled and their PE headers checked; they were not executed on a Windows machine in this build.
