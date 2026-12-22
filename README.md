# nvscope — NVIDIA driver support index, Windows + Linux

**nvscope is an independent project. It is not affiliated with, endorsed by, or sponsored by NVIDIA.** The `nv` prefix describes the subject (NVIDIA drivers); no NVIDIA logos or brand assets are used.

nvscope is **not a driver**. It does not replace, patch or install anything. It is a data tool: it reads the official NVIDIA driver packages themselves and answers one question well — *which driver releases support which GPU, and when did a card lose support?*

![nvscope CLI showing a GTX 1080 losing support at 590.48.01](assets/nvscope-cli.png)

*Real output of the Linux build: `nvscope card "GTX 1080"`, `nvscope dropped linux`, `nvscope compare 580.65.06 590.48.01 linux`.*

## What it does

- **Builds a support index from real driver packages**, not from a hand-written list.
  - Linux: downloads `NVIDIA-Linux-x86_64-<ver>.run`, extracts it, reads `supported-gpus/supported-gpus.json`.
  - Windows: downloads `<ver>-desktop-win10-win11-64bit-international-dch-whql.exe`, unpacks the 7-Zip archive, reads the `Display.Driver/*.inf` device lists (`PCI\VEN_10DE&DEV_xxxx`).
- **Answers per card**: which releases list it, the first and last release that does, the release where support ended, and any gaps in between.
- **Compares two releases**: what was added, what was removed.
- **`nvscope watch`** - reads the installed driver and the GPU on this machine, compares them with the newest indexed release, and warns when updating would drop support for that card. It works offline from the local index, and when it cannot read the driver or the GPU it lists exactly what is missing instead of guessing.
- **`nvscope atlas`** - the full map: every device against every indexed release, as a table, CSV, or a standalone HTML page. The published page is the atlas.
- **Optional NVML view** (`nvscope vram`): per-process VRAM use and current throttle reasons. If NVML or a GPU is not present, the command says so and shows nothing — it never invents numbers.
- Ships a **local web UI** (`nvscope ui`) and can export a **static site** (`nvscope export --html docs/index.html`).

![nvscope web page](assets/nvscope-site.png)

*The published page (the atlas): card lookup with per-OS support strips, the branch timeline, and the full device-by-release matrix.*

![nvscope support per release](assets/nvscope-chart.png)

*How many of the 1,187 indexed GPUs each release still lists, read from `nvscope.json` - the 590.48.01 drop is the support loss the tool exists to find.*

## Indexed releases

20 packages, 2021-07 → 2026-11. Dates are the HTTP `Last-Modified` of the official package, not release-notes dates.

| OS | Releases |
| --- | --- |
| Linux | 460.91.03, 470.74, 495.46, 510.47.03, 535.54.03, 545.29.06, 550.54.14, 555.58.02, 565.57.01, 570.86.16, 580.65.06, 580.196.11, 590.48.01, 620.85.02 |
| Windows | 472.12, 526.47, 536.23, 551.23, 580.88 |

This is a sample, not every release ever published.

## Install / build

Prebuilt binaries are attached to the release: `nvscope` (Linux x86_64) and `nvscope.exe` (Windows x86_64), both built from the same source.

From source:

```
cargo build --release
cargo run --release -- card 3070
```

Windows cross-build from Linux (what this repo's release was built with):

```
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

## Usage

```
nvscope releases                      # indexed driver releases
nvscope card "RTX 3070"               # support across releases, per OS
nvscope card 10DE:2482                # by PCI device id
nvscope dropped linux                 # cards that lost support, grouped by release
nvscope compare 580.65.06 590.48.01   # what changed between two releases
nvscope next                          # what the newest indexed release dropped
nvscope watch                         # installed vs newest: will an update drop this GPU?
nvscope atlas --q 1080                # device x release map
nvscope atlas --html atlas.html       # same map as a standalone page
nvscope atlas --csv > atlas.csv       # ... or as a matrix for a spreadsheet
nvscope local                         # installed driver on this machine
nvscope vram                          # per-process VRAM + throttle reasons (NVML)
nvscope ui --port 8777                # local web UI
nvscope export --html docs/index.html # static site
```

## How the data is read (and the two rules that matter)

1. **Linux `supported-gpus.json` lists more than the release supports.** Each chip may carry a `legacybranch` field (for example `"580.xx"`), which means the device is only driven by that older branch. nvscope counts a chip as supported by a release only when `legacybranch` is absent. Without this rule, a GTX 1080 would look "supported" by 620.x, which is false.
2. **Release ordering is by driver version, not by package date.** Long-lived branches (580.196.11 was rebuilt in 2026-11) would otherwise sort after newer branches and make the timeline read backwards.

## Verified against independent sources

See `VERIFICATION.md` for the checks and their exact outcomes, including one where nvscope's number and the vendor's own release note disagree on scope.

## Limits — read these

- **Coverage is a sample.** 14 Linux and 5 Windows packages. A card's "last supported release" is the last release *in this index*, not a promise about every release NVIDIA published.
- **Windows support is inferred from `.inf` device lists.** That is the set of device IDs the package installs a driver for; it does not model runtime restrictions, vendor/OEM lockdown, or `SUBSYS`-specific entries.
- **Linux support is inferred from `supported-gpus.json`** plus the `legacybranch` rule above.
- **No GPU here.** The NVML code path (`vram`) is written against the documented NVML ABI but was not executed against real hardware in this build; on a machine without NVML it reports unavailable, which is all that could be tested here.
- **Not a driver, not a compatibility promise.** "Supported" means the package lists the device. It says nothing about performance, features, or whether you should upgrade.
- Package downloads are large (Linux ~250-400 MB, Windows ~650-900 MB each).

## License

MIT. See `LICENSE`.
