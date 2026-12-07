# PoopLARP CPU + RAM Edition V3

Base: 61f64e4dc8b3320e53663357e16ddcd7d78eb2a4; no reset or removal of current custom optimizations.
Bogdy source: https://github.com/ByBogdy/victory-bogdy/commit/7b130165178c03a0d5c5af2defec9f36a13b5c72 (GPL-3.0-or-later).

* Mimalloc 0.1.52 / libmimalloc-sys 0.1.49: Bogdy switched global allocator with renamed LARP_MIMALLOC=0 fallback, selected once before allocation; diagnostics keep system allocator.
* Recording affinity mask: normalize priority only for the title's five recording workers, default normal floor; LARP_RECORD_PRIORITY=0 disables, above opts into above normal. No affinity changes, no persistent priority floor on later title priority calls. DStorage priority remains below-normal; LARP_DSTORAGE_PRIORITY=normal or lowest is available for A/B.
* Frame preparation: cache depth-bounds COM interface, avoid second pacing clock lock for diagnostic classification, reuse per-thread command allocator vectors; existing fast submission-plan hash retained.
* DStorage retains pending command capacity up to 256 KiB per lane. Request ordering, staging reservation, worker counts and cache keys unchanged.
* Idle command allocators capped at 64 direct and 16 copy; active leases unaffected. Staging keeps at most 4 completed spare 16 MiB arenas per pool at sweep, besides current and live arenas. No fence wait to enforce caps. Existing idle expiry stays.
* Retirement drains preserve original enqueue order, completion predicate, synchronous completion actions, and release-only reaper policy. No early release.
* Streamed placements borrow the input slice when no filtering is needed. No guest backing, descriptor, VRAM residency, temporal history, shader translation or GPU synchronization changes. Existing sparse backing and immutable final-range handling remain intact.

No change to shader translation or BCPack identity in this commit. Keep caches.
Targets (5–8 ms CPU, 25–40% RAM, 30 native FPS) are unmeasured.
Do not infer leak elimination or rendering correctness from a compile. Investigated Bogdy's interpolation/particle fix and optional copy slabs; not ported without a verified reproducer and cache/correctness tests. Current baseline has its own address-table and lifetime rules; no speculative decommit/dedup of live guest buffers.
