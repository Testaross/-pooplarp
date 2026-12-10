# P8 on Windows Zen 3

Use PowerShell 7.4 or later, the Rust toolchain in `rust-toolchain.toml`, Windows SDK DXC, MSVC build tools, and LLVM `clang-cl`. Add `llvm-tools` to the pinned Rust toolchain with `rustup component add llvm-tools` from the repository root.

`Build-Zen3.ps1 -Mode Release` builds the uninstrumented runner. `-Mode Training` builds a separate runner with `larp-hle/pgo-gen`. Both build with full PDBs, `znver3`, AVX2, FMA, BMI2, optimization level 3, fat LTO, and one codegen unit. The C and C++ dependencies use clang-cl with Zen 3 targeting. Supply `-ClangCl` if clang-cl is not in `PATH`.

The Zen 3 executables default to `LARP_FP16_FULL=1`, `LARP_TEXHEAP_FIT=1`, `LARP_REAPER_NORMAL_PRIORITY=1` and `LARP_CULL_FIRST=1`. Explicit environment settings win. Native FP16 still requires device support. Shader and pipeline caches use the existing validation keys, and translations compiled with different settings may rebuild.

## Collect a gameplay profile

Copy the Training artifact's `larp-pgo-training.exe` and matching PDB beside the installed `larp.exe`. If building locally, copy and rename the Training build's `larp.exe` and `larp.pdb` together. Leave the normal executable in place. Use the paired replacement shader directory from the same source revision. Keep a backup of any saves used for training.

```powershell
./Start-PgoTraining.ps1 -InstallRoot 'F:/gta 6/LARP-Overdrive-v1.2.5/Larp' `
    -ProfileDirectory 'C:/profiles/p8-run-01' -DurationSeconds 180
```

Use a fresh profile directory per run. With no duration, the script waits while you play. Run the stop command from another PowerShell session, or close the game normally. The launcher sets `LARP_PGO_STOP_FILE` for the game so it can shut down and flush its counters. Keep the training runs representative of your gameplay.

```powershell
./Start-PgoTraining.ps1 -Stop -ProfileDirectory 'C:/profiles/p8-run-01'
```

## Build with profile data

Use the same source revision and pinned Rust toolchain as the training build. Pass `-RepoRoot` explicitly when using the scripts copied out of a CI artifact. The merge script finds the compiler-matched `llvm-profdata` and keeps the optimized result separate from the training executable.

```powershell
./Merge-PgoAndBuild.ps1 -RepoRoot 'C:/VIctory-rtx/PoopLARP-Overdrive' `
    -ProfileDirectory 'C:/profiles/p8-run-01','C:/profiles/p8-run-02' `
    -MergedProfile 'C:/profiles/p8-gameplay.profdata'
```
