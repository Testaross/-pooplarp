# LARP Overdrive — P0 CUDA interop and memory processing

Base: stock larpcity/larp cb5d7f63daea6511946979887c7ffceb70fa6669. See v1.2.5-notes.md for live-build changes; this probe remains standalone. No changes to normal LARP execution,
shader caches, allocator, game hooks, game assets, or default configuration.
This separate experiment is not a performance build of the game.

## What the probe proves (if it passes locally)

* Select a matching NVIDIA CUDA / DXGI adapter by LUID; no software adapter.
* Import one dedicated shared D3D12 default-heap resource into CUDA, no
  additional CUDA copy of the compared data.
* D3D12 uploads two 16 MiB test regions; CUDA compares all 256 64 KiB pages
  with one block per page and writes one 32-bit flag per page.
* A shared D3D12 fence orders D3D12 upload -> CUDA comparison -> D3D12
  readback. No CPU wait in between. One final bounded CPU wait.
* D3D12 reads back just 1024 bytes of flags. The payload is synthetic, not
  real title memory. Clean, sparse and dense modes verify exact results.
* Report CUDA event kernel duration and cold end-to-end time; neither is a
  game frame-time measurement. This test does not yet compact or retrieve
  actual changed bytes, and it does not remove baseline snapshots.

## Build / run

Download the compiled Windows probe from the Overdrive CUDA probe workflow.
Only a compatible NVIDIA driver is needed to run it. No CUDA toolkit
installation is required for this executable; it loads the CUDA driver
from System32 and JIT compiles the included PTX. Run with the game closed:

    .\overdrive-cuda-probe.exe clean
    .\overdrive-cuda-probe.exe sparse
    .\overdrive-cuda-probe.exe dense

Expected dirty counts are 0, 3, 256. Save the three PASS lines and timing
lines. Failure is fatal to this standalone process, not a fallback inside
the game. GPU execution cannot be verified on a CPU-only hosted runner.

To build manually, use an x64 VS developer shell with a CUDA Toolkit
installed and compile against its official cuda.h:

    cl /nologo /std:c++17 /EHsc /O2 /W4 /I"%CUDA_PATH%\include" experiments\overdrive\cuda_probe.cpp /Fe:overdrive-cuda-probe.exe /link d3d12.lib dxgi.lib

## Next gates

1. Run all three modes on the target RTX 4090, then measure repeated warm
   kernels with several sizes and dirty ratios against the existing D3D12
   comparison path (including fence/queue overhead). Do not infer game
   performance from synthetic timings.
2. Factor the interop into a guarded backend. Select the exact existing
   host adapter; import only compatible allocations; own handles and
   fence lifetimes; no global CUDA synchronizations. Fall back to stock
   LARP on unsupported devices or initialization failure. No live fallback
   while CUDA work is in flight.
3. Prototype changed-byte compaction for card shadows, retaining original
   byte merge and overlapping CPU-write semantics. Compare end-to-end
   costs against LARP's existing GPU diff implementation.
4. Separately benchmark nvCOMP zlib/Deflate for validated GPU-only asset
   destinations; preserve format, bounds, checksum and request ordering.
   Never redirect title CPU-readable destinations to inaccessible VRAM.
5. Consider render-command batching and Work Graphs only after tracing
   actual CPU bottlenecks. Engine animation, physics and speculative
   rendering require separate research and are not implemented.

Sources: NVIDIA CUDA Driver API external resource interoperability:
https://docs.nvidia.com/cuda/cuda-driver-api/cuda_driver_api/group__CUDA__EXTRES__INTEROP.html
