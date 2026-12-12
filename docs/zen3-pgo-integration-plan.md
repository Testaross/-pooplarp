# Zen 3 PGO performance integration tracking (experimental)

Target: `overdrive/p8-zen3-pgo` on Ryzen 7 5800X3D / RTX 4090 24 GB, Windows 11. This document describes the separate staging branch `overdrive/zen3-pgo-fps-pr-ports`. **No game build, test suite, profiling run, or native-FPS benchmark has been executed for these ports.** Do not overwrite the active PGO branch until tested.

## Ported in staging

- [x] [CNF #2903](https://github.com/larpcity/larp/pull/2903): unity-pitch APU conversion fast path, including bit-identical-state regression test.
- [x] [CNF #4154](https://github.com/larpcity/larp/pull/4154): queued non-lasting graphics pipeline compilations remain worker-owned while waiting; test cases included. Upstream PR is **open and intentionally draft**, and [#2673](https://github.com/larpcity/larp/pull/2673) proposes a broader async strategy. Reconcile their overlap rather than stack blindly.

## Already present in the source on the base Zen 3 PGO branch

- [x] [CNF #2023](https://github.com/larpcity/larp/pull/2023): `LARP_DSP_REVERB` optional CPU convolution bypass. **Diagnostic only**, changes audio; keep the default enabled.
- [x] [CNF #2226](https://github.com/larpcity/larp/pull/2226): `copyback.rs` in-place source-pointer deduplication / avoiding a separate scratch vector.
- [x] [CNF #2338](https://github.com/larpcity/larp/pull/2338): reusable `ObjectsTable.meeting_scratch` for removal/replacement.

## Requires manual rebasing / architecture review

- [ ] [CNF #3458](https://github.com/larpcity/larp/pull/3458): static table views -> root SRVs. **Hard (8/10).** The 12 upstream patches did not apply cleanly against this branch; all 12 file contexts mismatch. Shader translation, host root signatures, cache version and 4090 rendering correctness must be updated together. Invalidate affected shader caches intentionally; verify no black textures / lighting flicker.
- [ ] [CNF #4113](https://github.com/larpcity/larp/pull/4113): optional streamed texture heap compaction. **Hard (8/10)**, PR closed upstream. Only 3 of 5 files apply mechanically. Requires manual reconcile with existing `d3d12ma/shim.cpp` and mip residency. Avoid enabling by default until VRAM allocator stress testing.
- [ ] **VODKA texture streaming / aiming stutter:** [#680 is an ISSUE, not a PR](https://github.com/skuza-oss/vodka/issues/680). The [v0.6.1 release](https://github.com/skuza-oss/vodka/releases/tag/v0.6.1) credits [iPixzl/larp commit ba78cbc](https://github.com/iPixzl/larp/commit/ba78cbcbebeb9a236ac6ce1632a5e6ca3cdfb484) for early replenishment of upload arenas. **Hard (8/10)** on this base: our `texevents.rs` lacks the referenced `ahead`, `SPARES`, and `LARP_UPLOAD_ARENA_AHEAD` framework. Must bring the prerequisite upload-arena subsystem as a coherent port, not inject a couple of lines.
- [ ] **VODKA GPU detiling:** **Very hard (9/10)**, requires compatible texture-format conversion, compute queue and resource-state tracking, and GPU-resident destination. Profile synchronous wait costs before porting; do not add forced GPU/CPU round-trips.
- [ ] **Bogdy v2.1 per-thread queues / submission scheduling:** **Very hard (9/10)**. Compare [engine commit 252ecae0](https://github.com/ByBogdy/victory-bogdy/commit/252ecae0) to our host scheduling architecture; avoid mixing two queue ownership models without explicit fence, lifetime and ordering invariants. Bogdy's published performance numbers were measured on AMD Radeon and are not RTX 4090 results.

## Validation gate before merging into active branch

1. Run `cargo fmt --check`, targeted `larp-hle` APU unit tests, `larp-gpu` pipeline tests and `cargo check --locked` on Windows with the required target/toolchain. Preserve the PGO and Zen 3 compilation profile.
2. Compare unchanged save/settings and existing shader/pipeline caches at 3440x1440, Series X mode, on the Ryzen 5800X3D + RTX 4090. Mark intentional cache format changes.
3. Measure native frame times (median/P95/P99), CPU render-thread wait, submission time, shader compile time, GPU busy/idle, copy-queue wait, VRAM budget, working set and texture corruption, not just reported CPU utilization or frame generation output.
4. First test new features individually. Keep only improvements that reduce critical-path latency or improve measured frame pacing without visual regressions.
5. **Do not compile or trigger Actions until the user explicitly requests it.**

Baseline reported in earlier user tests: ~28 native FPS, ~35.71 ms/frame. Reaching 30 native FPS requires ~2.38 ms of actual frame-time improvement; porting source patches alone is not proof of this gain.
