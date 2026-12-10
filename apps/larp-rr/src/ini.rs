//! `options.ini` reader/writer for LARP-RR: preserves user comments, formatting, and existing
//! keys while adding DLSS 4.5 Ray Reconstruction and simplified VRAM controls.

use std::path::{Path, PathBuf};

pub struct OptionDef {
    pub key: &'static str,
    pub label: &'static str,
    pub default: &'static str,
    pub about: &'static str,
    /// `(ini_value, display_label, optional_env_pair)`
    pub values: &'static [(&'static str, &'static str, Option<(&'static str, &'static str)>)],
}

pub const OPTIONS: &[OptionDef] = &[
    // --- Launch & System ---
    OptionDef {
        key: "warm_up",
        label: "Pipeline Warm-Up",
        default: "used",
        about: "Controls which GPU pipelines prepare on startup. 'Used' warms only pipelines from past runs for fast loading; 'All' prepares every known pipeline up front to minimize in-game shader stutter.",
        values: &[
            ("used", "Used (Fast Start)", Some(("LARP_WARM", "used"))),
            ("all", "All (Pre-warm Everything)", Some(("LARP_WARM", "all"))),
        ],
    },
    OptionDef {
        key: "pipeline_compile",
        label: "Pipeline Compilation Mode",
        default: "async",
        about: "Controls what happens when an uncached shader pipeline is hit during gameplay. Async (default) compiles in the background with no freezes; Safe Async waits on occlusion/UAV draws; Sync / Wait (LarpCity style) stalls briefly to compile up front with zero pop-in or missing meshes/lighting.",
        values: &[
            ("async", "Async (No Stutter — Default)", None),
            ("safe", "Safe Async (Wait Occlusion/UAV)", Some(("LARP_COMPILE_ASYNC", "off"))),
            ("sync", "Sync / Wait (No Pop-In)", Some(("LARP_COMPILE_ASYNC", "off"))),
        ],
    },
    OptionDef {
        key: "priority",
        label: "Process Priority",
        default: "normal",
        about: "Windows CPU scheduling priority for the game process. Higher priority can reduce frame-time spikes when background apps are running.",
        values: &[
            ("normal", "Normal", None),
            ("above", "Above Normal", None),
            ("high", "High", None),
        ],
    },
    OptionDef {
        key: "extra_cpu_opt",
        label: "Extra CPU Optimizations",
        default: "off",
        about: "Enables LarpCeption CPU optimizations (native-Rust recompilation of hot CPU functions, task-graph worker wake, SysDependency user-space futex, AVX2 BCPack decompression, and 16-bit record-set overflow guard). Off by default; turn On to test whether these switches improve CPU performance on your system.",
        values: &[
            ("off", "Off (Default)", None),
            ("on", "On (LarpCeption)", Some(("LARP_EXTRA_CPU_OPT", "1"))),
        ],
    },
    OptionDef {
        key: "movies",
        label: "Intro & Cutscene Videos",
        default: "play",
        about: "Controls Bink video playback. 'Skip Logos' skips studio intros; 'Skip All' skips all pre-rendered videos.",
        values: &[
            ("play", "Play All", None),
            ("logos", "Skip Logos & Intros", Some(("LARP_SKIP_BINK", "1"))),
            ("all", "Skip All Videos", Some(("LARP_SKIP_BINK", "all"))),
        ],
    },
    OptionDef {
        key: "trainer",
        label: "Mod / Trainer Support",
        default: "on",
        about: "Loads compatible local trainer DLLs (such as Menyoo dxgi.dll) placed beside larp.exe when On.",
        values: &[
            ("on", "On", Some(("LARP_TRAINER", "1"))),
            ("off", "Off", None),
        ],
    },
    OptionDef {
        key: "log_level",
        label: "Log Detail",
        default: "full",
        about: "Controls how much information is written to logs\\play.log on each launch. Keep Full for troubleshooting.",
        values: &[
            ("full", "Full (Info & Diagnostics)", None),
            ("warnings", "Warnings & Errors Only", Some(("LARP_LOG", "warn"))),
        ],
    },
    // --- Display & Picture ---
    OptionDef {
        key: "frame_rate",
        label: "Frame Rate Cap",
        default: "60",
        about: "Target engine frame rate cap (30, 40, or 60 FPS). Higher values provide smoother motion when your CPU/GPU can sustain them.",
        values: &[
            ("30", "30 FPS", Some(("LARP_FRAME_RATE", "30"))),
            ("40", "40 FPS", Some(("LARP_FRAME_RATE", "40"))),
            ("60", "60 FPS", Some(("LARP_FRAME_RATE", "60"))),
        ],
    },
    OptionDef {
        key: "resolution",
        label: "Output Resolution",
        default: "default",
        about: "Output resolution rendered by the game. Default follows F10 or your desktop size. Ultrawide sizes (2560x1080, 3440x1440, 5120x1440) run natively.",
        values: &[
            ("default", "Default (F10 / Desktop)", None),
            ("1280x720", "1280 x 720 (720p)", Some(("LARP_RESOLUTION", "1280x720"))),
            ("1600x900", "1600 x 900 (900p)", Some(("LARP_RESOLUTION", "1600x900"))),
            ("1920x1080", "1920 x 1080 (1080p)", Some(("LARP_RESOLUTION", "1920x1080"))),
            ("2560x1080", "2560 x 1080 (21:9)", Some(("LARP_RESOLUTION", "2560x1080"))),
            ("2560x1440", "2560 x 1440 (1440p)", Some(("LARP_RESOLUTION", "2560x1440"))),
            ("3440x1440", "3440 x 1440 (21:9)", Some(("LARP_RESOLUTION", "3440x1440"))),
            ("3840x2160", "3840 x 2160 (4K UHD)", Some(("LARP_RESOLUTION", "3840x2160"))),
            ("5120x1440", "5120 x 1440 (32:9)", Some(("LARP_RESOLUTION", "5120x1440"))),
        ],
    },
    OptionDef {
        key: "display_mode",
        label: "Display Mode",
        default: "default",
        about: "Window presentation mode at startup. Borderless fills the entire monitor without exclusive fullscreen flicker. You can also toggle live in F10 or with Alt+Enter.",
        values: &[
            ("default", "Default (F10)", None),
            ("window", "Windowed", Some(("LARP_DISPLAY_MODE", "window"))),
            ("borderless", "Borderless Fullscreen", Some(("LARP_DISPLAY_MODE", "borderless"))),
        ],
    },
    OptionDef {
        key: "vsync",
        label: "V-Sync / Tearing Control",
        default: "off",
        about: "Controls DXGI swap-chain sync and tearing. Off (default) allows VRR/G-Sync tearing for lowest latency. Use No Tearing or Full V-Sync if DLSS Frame Generation flickers in focused fullscreen/borderless.",
        values: &[
            ("off", "Off (Allow Tearing / VRR)", None),
            ("no-tearing", "No Tearing (FG Anti-Flicker)", Some(("LARP_VSYNC", "no-tearing"))),
            ("on", "On (Full V-Sync)", Some(("LARP_VSYNC", "on"))),
        ],
    },
    OptionDef {
        key: "hdr",
        label: "HDR10 Output",
        default: "off",
        about: "Enables HDR10 rendering when Windows HDR is active on your display. Leave Off for standard SDR monitors.",
        values: &[
            ("off", "Off (SDR)", None),
            ("on", "On (HDR10)", Some(("LARP_HDR", "1"))),
        ],
    },
    OptionDef {
        key: "first_person",
        label: "First-Person Mode",
        default: "default",
        about: "Enables first-person camera view on foot and in vehicles. Can also be toggled live with F7 or in F10.",
        values: &[
            ("default", "Default (F10)", None),
            ("off", "Off", Some(("LARP_FIRST_PERSON", "0"))),
            ("on", "On", Some(("LARP_FIRST_PERSON", "1"))),
        ],
    },
    OptionDef {
        key: "hud_placement",
        label: "Ultrawide HUD Placement",
        default: "default",
        about: "Places the minimap/radar either centered in 16:9 or anchored at the ultrawide screen edges.",
        values: &[
            ("default", "Default (F10)", None),
            ("centered", "Centered (16:9 Safe)", Some(("LARP_HUD_PLACEMENT", "centered"))),
            ("edges", "Screen Edges (Ultrawide)", Some(("LARP_HUD_PLACEMENT", "screen edges"))),
        ],
    },
    OptionDef {
        key: "hud_scale",
        label: "Ultrawide HUD Scale",
        default: "default",
        about: "Adjusts radar size when running on an ultrawide aspect ratio.",
        values: &[
            ("default", "Default (F10)", None),
            ("50%", "50%", Some(("LARP_HUD_SCALE", "50%"))),
            ("75%", "75%", Some(("LARP_HUD_SCALE", "75%"))),
            ("100%", "100%", Some(("LARP_HUD_SCALE", "100%"))),
            ("125%", "125%", Some(("LARP_HUD_SCALE", "125%"))),
            ("150%", "150%", Some(("LARP_HUD_SCALE", "150%"))),
        ],
    },
    // --- Upscaling & DLSS 4.5 Ray Reconstruction ---
    OptionDef {
        key: "upscaler",
        label: "Upscaler",
        default: "default",
        about: "Selects the image upscaler. Default lets you switch live in F10 (auto-selects DLSS on NVIDIA GPUs, else AMD FSR).",
        values: &[
            ("default", "Default (F10)", None),
            ("dlss", "NVIDIA DLSS", Some(("LARP_UPSCALER", "dlss"))),
            ("fsr", "AMD FSR", Some(("LARP_UPSCALER", "fsr"))),
            ("dittosr", "DittoSR", Some(("LARP_UPSCALER", "dittosr"))),
            ("off", "Off (Native / Game TAA)", Some(("LARP_UPSCALER", "off"))),
        ],
    },
    OptionDef {
        key: "upscaler_quality",
        label: "Upscaler Quality",
        default: "default",
        about: "Internal render resolution before upscaling. DLAA runs at 100% native resolution; Performance renders at 50% per axis.",
        values: &[
            ("default", "Default (F10)", None),
            ("dlaa", "DLAA (100% Native)", Some(("LARP_UPSCALER_SCALE", "1"))),
            ("ultra-quality", "Ultra Quality (77%)", Some(("LARP_UPSCALER_SCALE", "0.77"))),
            ("quality", "Quality (67%)", Some(("LARP_UPSCALER_SCALE", "0.6667"))),
            ("balanced", "Balanced (58%)", Some(("LARP_UPSCALER_SCALE", "0.58"))),
            ("performance", "Performance (50%)", Some(("LARP_UPSCALER_SCALE", "0.5"))),
            ("ultra-performance", "Ultra Performance (33%)", Some(("LARP_UPSCALER_SCALE", "0.3334"))),
        ],
    },
    OptionDef {
        key: "dlss_rr",
        label: "DLSS 4.5 Ray Reconstruction",
        default: "default",
        about: "Replaces traditional denoising with NVIDIA DLSS 4.5 Ray Reconstruction (nvngx_dlssd.dll) for sharper ray-traced reflections and lighting. Leave Default to toggle live in F10.",
        values: &[
            ("default", "Default (F10)", None),
            ("on", "On (DLSS-RR Active)", Some(("LARP_DLSS_RR", "1"))),
            ("off", "Off", Some(("LARP_DLSS_RR", "0"))),
        ],
    },
    OptionDef {
        key: "rr_model",
        label: "Ray Reconstruction Model",
        default: "default",
        about: "DLSS-RR transformer model preset. Preset F is the recommended DLSS 4.5 preset for clean reflections and stability.",
        values: &[
            ("default", "Default (F10 / Preset F)", None),
            ("f", "Preset F (Recommended)", Some(("LARP_DLSS_RR_PRESET", "F"))),
            ("e", "Preset E", Some(("LARP_DLSS_RR_PRESET", "E"))),
            ("d", "Preset D", Some(("LARP_DLSS_RR_PRESET", "D"))),
        ],
    },
    OptionDef {
        key: "rr_hit_distance",
        label: "RR Specular Hit Distance",
        default: "default",
        about: "Feeds physical ray hit distance into DLSS-RR so near reflections stay razor-sharp while distant reflections soften naturally.",
        values: &[
            ("default", "Default (F10 / On)", None),
            ("on", "On", Some(("LARP_DLSS_RR_HIT_DIST", "1"))),
            ("off", "Off", Some(("LARP_DLSS_RR_HIT_DIST", "0"))),
        ],
    },
    OptionDef {
        key: "rr_rt_denoiser",
        label: "RR Reflection Denoiser",
        default: "default",
        about: "Controls how much of the game's temporal reflection history blends before DLSS-RR. Stock is cleanest in motion; Blend 0.75 or 0.50 lets DLSS-RR resolve more raw reflection detail.",
        values: &[
            ("default", "Default (F10 / Stock)", None),
            ("stock", "Stock (Cleanest Motion)", Some(("LARP_DLSS_RR_RT_BLEND", "1.0"))),
            ("blend_75", "Blend 0.75 (Balanced)", Some(("LARP_DLSS_RR_RT_BLEND", "0.75"))),
            ("blend_50", "Blend 0.50 (More RR Detail)", Some(("LARP_DLSS_RR_RT_BLEND", "0.50"))),
        ],
    },
    OptionDef {
        key: "rr_shadow_denoiser",
        label: "RR Shadow Denoiser",
        default: "default",
        about: "Stock keeps the engine's RT shadow filter; Bypass passes noisier raw RT shadows for DLSS-RR to reconstruct directly.",
        values: &[
            ("default", "Default (F10 / Stock)", None),
            ("stock", "Stock", Some(("LARP_DLSS_RR_SHADOW_BYPASS", "0"))),
            ("bypass", "Bypass", Some(("LARP_DLSS_RR_SHADOW_BYPASS", "1"))),
        ],
    },
    OptionDef {
        key: "frame_generation",
        label: "Frame Generation",
        default: "default",
        about: "Generates intermediate frames (2x, 3x, 4x) to boost smoothness on high-refresh monitors. Leave Default to toggle live in F10.",
        values: &[
            ("default", "Default (F10)", None),
            ("off", "Off", Some(("LARP_FRAME_GENERATION", "off"))),
            ("2x", "2x (1 Generated Frame)", Some(("LARP_FRAME_GENERATION", "2x"))),
            ("3x", "3x (2 Generated Frames)", Some(("LARP_FRAME_GENERATION", "3x"))),
            ("4x", "4x (3 Generated Frames)", Some(("LARP_FRAME_GENERATION", "4x"))),
        ],
    },
    OptionDef {
        key: "frame_generator",
        label: "Frame Generator",
        default: "default",
        about: "Backend used when Frame Generation is enabled (NVIDIA DLSS FG, AMD FSR FG, Skodar/Streamline, MVFG, or Ditto).",
        values: &[
            ("default", "Default (F10)", None),
            ("dlss", "NVIDIA DLSS", Some(("LARP_FRAME_GENERATOR", "dlss"))),
            ("fsr", "AMD FSR", Some(("LARP_FRAME_GENERATOR", "fsr"))),
            ("skodar", "Skodar (Streamline)", Some(("LARP_FRAME_GENERATOR", "skodar"))),
            ("mvfg", "MVFG", Some(("LARP_FRAME_GENERATOR", "mvfg"))),
            ("ditto", "Ditto", Some(("LARP_FRAME_GENERATOR", "ditto"))),
        ],
    },
    OptionDef {
        key: "fg_backend",
        label: "DLSS FG Backend",
        default: "native",
        about: "Selects Native NGX or NVIDIA Streamline for DLSS Frame Generation.",
        values: &[
            ("native", "Native", None),
            ("streamline", "NVIDIA Streamline", Some(("LARP_FG_BACKEND", "streamline"))),
        ],
    },
    OptionDef {
        key: "mfg_unlocker",
        label: "MFG Unlocker (RTX 20/30)",
        default: "off",
        about: "Loads a user-supplied MFG-Unlocker winmm.dll (in bin\\mfg\\) for DLSS Frame Generation on older RTX 20/30 GPUs.",
        values: &[
            ("off", "Off", None),
            ("on", "On", Some(("LARP_MFG_UNLOCKER", "1"))),
        ],
    },
    OptionDef {
        key: "sharpening",
        label: "Upscaler Sharpening",
        default: "default",
        about: "Built-in sharpening applied by the active upscaler. Leave Default to adjust live in F10.",
        values: &[
            ("default", "Default (F10)", None),
            ("off", "Off", Some(("LARP_SHARPENING", "off"))),
            ("0.2", "0.2 (Subtle)", Some(("LARP_SHARPENING", "0.2"))),
            ("0.4", "0.4 (Light)", Some(("LARP_SHARPENING", "0.4"))),
            ("0.6", "0.6 (Medium)", Some(("LARP_SHARPENING", "0.6"))),
            ("0.8", "0.8 (Strong)", Some(("LARP_SHARPENING", "0.8"))),
            ("1", "1.0 (Maximum)", Some(("LARP_SHARPENING", "1"))),
        ],
    },
    OptionDef {
        key: "luma_sharpen",
        label: "Post-Upscale Luma Sharpen",
        default: "off",
        about: "Lightweight brightness-only sharpening pass applied after upscaling to restore crisp edges without color halos.",
        values: &[
            ("off", "Off", None),
            ("0.2", "0.2 (Subtle)", Some(("LARP_LUMASHARPEN", "0.2"))),
            ("0.4", "0.4 (Light)", Some(("LARP_LUMASHARPEN", "0.4"))),
            ("0.65", "0.65 (Medium)", Some(("LARP_LUMASHARPEN", "0.65"))),
            ("0.8", "0.8 (Strong)", Some(("LARP_LUMASHARPEN", "0.8"))),
            ("1.0", "1.0 (Maximum)", Some(("LARP_LUMASHARPEN", "1.0"))),
        ],
    },
    // --- VRAM & Memory Tuning (Simplified Names + Clear Descriptions; VRAM caps OFF by default!) ---
    OptionDef {
        key: "shared_gpu_memory",
        label: "Shared GPU Memory",
        default: "auto",
        about: "Shares VRAM between temporary render targets that are not used at the same time. Turning On saves significant VRAM on 12-16 GB GPUs; set Off if you see flickering or graphical artifacts. Auto enables it only on cards under 10 GB.",
        values: &[
            ("auto", "Auto (< 10 GB Cards)", None),
            ("off", "Off (Safest / Dedicated)", Some(("LARP_ALIAS_SHARE", "0"))),
            ("on", "On (Save VRAM)", Some(("LARP_ALIAS_SHARE", "1"))),
        ],
    },
    OptionDef {
        key: "texture_cache_cap",
        label: "Texture Cache Cap",
        default: "off",
        about: "Caps how much recently unloaded texture data stays cached in VRAM for instant reuse. Off (default) leaves caching uncapped within GPU budget; Auto Cap (1/24 VRAM) or 256-1024 MB helps prevent long-session VRAM growth.",
        values: &[
            ("off", "Off (Default)", None),
            ("auto", "Auto Cap (1/24 VRAM)", Some(("LARP_KEPT_AUTO_CAP", "1"))),
            ("256", "256 MB (Max Savings)", Some(("LARP_KEPT_BYTES_MB", "256"))),
            ("512", "512 MB (Balanced Low)", Some(("LARP_KEPT_BYTES_MB", "512"))),
            ("1024", "1024 MB (Balanced)", Some(("LARP_KEPT_BYTES_MB", "1024"))),
            ("1536", "1536 MB", Some(("LARP_KEPT_BYTES_MB", "1536"))),
            ("2048", "2048 MB (High Cache)", Some(("LARP_KEPT_BYTES_MB", "2048"))),
            ("3072", "3072 MB", Some(("LARP_KEPT_BYTES_MB", "3072"))),
            ("4096", "4096 MB (Very High)", Some(("LARP_KEPT_BYTES_MB", "4096"))),
        ],
    },
    OptionDef {
        key: "tex_block_mb",
        label: "Texture Heap Block Size",
        default: "default",
        about: "Size of each VRAM texture heap block (DILIH). Smaller blocks (32 MB) empty and return to Windows faster on 8-12 GB cards; 64 MB is the standard default.",
        values: &[
            ("default", "64 MB (Default)", None),
            ("auto", "Auto (32 MB on <=8 GB)", Some(("LARP_TEX_BLOCK_MB", "auto"))),
            ("32", "32 MB (Faster Reclaim)", Some(("LARP_TEX_BLOCK_MB", "32"))),
            ("128", "128 MB (Larger Blocks)", Some(("LARP_TEX_BLOCK_MB", "128"))),
        ],
    },
    OptionDef {
        key: "card_reserve_mb",
        label: "VRAM Headroom Reserve",
        default: "default",
        about: "Free VRAM buffer kept inside texture heaps before trimming old cached textures (DILIH). Auto uses 1/16 of your GPU memory budget.",
        values: &[
            ("default", "Auto (1/16 VRAM)", None),
            ("256", "256 MB", Some(("LARP_CARD_RESERVE_MB", "256"))),
            ("512", "512 MB", Some(("LARP_CARD_RESERVE_MB", "512"))),
            ("1024", "1024 MB", Some(("LARP_CARD_RESERVE_MB", "1024"))),
        ],
    },
    OptionDef {
        key: "stream_budget",
        label: "Streamed Memory Budget",
        default: "default",
        about: "Tells the game engine how much VRAM (in MB) it can budget for streamed world textures and geometry. Lower than console default (6236 MB Series X / 3977 MB Series S) scales down textures automatically to fit smaller GPUs.",
        values: &[
            ("default", "Auto (Console Default)", None),
            ("1500", "1500 MB", None),
            ("2000", "2000 MB", None),
            ("2500", "2500 MB", None),
            ("3000", "3000 MB", None),
            ("3500", "3500 MB", None),
            ("4000", "4000 MB", None),
            ("5000", "5000 MB", None),
            ("6000", "6000 MB", None),
        ],
    },
    OptionDef {
        key: "texture_detail",
        label: "Texture Detail",
        default: "default",
        about: "Steps streamed world textures down by 1 or 2 mip levels (each step cuts texture VRAM roughly to a quarter). Leave Default to adjust live in F10.",
        values: &[
            ("default", "Default (F10 / Full)", None),
            ("full", "Full Quality", Some(("LARP_TEXTURE_DETAIL", "0"))),
            ("1-down", "1 Level Down (Save VRAM)", Some(("LARP_TEXTURE_DETAIL", "1"))),
            ("2-down", "2 Levels Down (Max Savings)", Some(("LARP_TEXTURE_DETAIL", "2"))),
        ],
    },
    OptionDef {
        key: "driver_cache_trim",
        label: "Driver Shader Cache Trim",
        default: "on",
        about: "Periodically trims NVIDIA's mapped shader cache pages out of the process working set (bandaid/DILIH) to reduce RAM footprint without affecting frame rate.",
        values: &[
            ("on", "On (Recommended)", Some(("LARP_DRIVER_CACHE_TRIM", "1"))),
            ("off", "Off", Some(("LARP_DRIVER_CACHE_TRIM", "off"))),
        ],
    },
    OptionDef {
        key: "backbuffer_budget",
        label: "Backbuffer Pool Sizing",
        default: "fit",
        about: "Sizes the GPU backbuffer pool to match your output resolution instead of wasting fixed console headroom (bandaid).",
        values: &[
            ("fit", "Fit Output (Recommended)", Some(("LARP_BACKBUFFER_BUDGET", "fit"))),
            ("off", "Console Default", Some(("LARP_BACKBUFFER_BUDGET", "off"))),
        ],
    },
    OptionDef {
        key: "rt_struct_cache",
        label: "RT Structure Cache",
        default: "off",
        about: "Caches rehydrated ray-tracing acceleration structures across frames to skip redundant BVH rebuilds (uses slightly more VRAM).",
        values: &[
            ("off", "Off (Default)", None),
            ("on", "On (Cache RT BVHs)", Some(("LARP_RT_STRUCT_CACHE", "1"))),
        ],
    },
    OptionDef {
        key: "arena_keep",
        label: "System RAM Arena Cache",
        default: "256",
        about: "Keeps recently freed system RAM pages committed so the CPU does not repeatedly allocate and zero memory during fast traversal (bandaid). Default 256 MB is optimal for 16-64 GB systems.",
        values: &[
            ("256", "256 MB (Recommended)", Some(("LARP_ARENA_KEEP", "256"))),
            ("0", "Off (0 MB)", Some(("LARP_ARENA_KEEP", "off"))),
            ("128", "128 MB", Some(("LARP_ARENA_KEEP", "128"))),
            ("512", "512 MB", Some(("LARP_ARENA_KEEP", "512"))),
        ],
    },
    OptionDef {
        key: "nv_user_zero",
        label: "NVIDIA Dark Mesh Fix",
        default: "auto",
        about: "Fixes an NVIDIA shader compiler bug (DILIH #2811) where certain car doors or submeshes turn solid black at oblique camera angles. Auto enables it on NVIDIA GPUs.",
        values: &[
            ("auto", "Auto (On for NVIDIA)", None),
            ("on", "Force On", Some(("LARP_NV_USER_ZERO", "1"))),
            ("off", "Off", Some(("LARP_NV_USER_ZERO", "0"))),
        ],
    },
    // --- Visual Effects ---
    OptionDef {
        key: "exposure",
        label: "Exposure Offset",
        default: "default",
        about: "Adjusts overall picture brightness in EV stops. Leave Default to tune live in F10.",
        values: &[
            ("default", "Default (F10)", None),
            ("-1.5", "-1.5 EV", Some(("LARP_EXPOSURE", "-1.5"))),
            ("-1.0", "-1.0 EV", Some(("LARP_EXPOSURE", "-1.0"))),
            ("-0.5", "-0.5 EV", Some(("LARP_EXPOSURE", "-0.5"))),
            ("-0.25", "-0.25 EV", Some(("LARP_EXPOSURE", "-0.25"))),
            ("0.0", "0.0 EV (Neutral)", Some(("LARP_EXPOSURE", "0.0"))),
            ("+0.25", "+0.25 EV", Some(("LARP_EXPOSURE", "0.25"))),
            ("+0.5", "+0.5 EV", Some(("LARP_EXPOSURE", "0.5"))),
            ("+1.0", "+1.0 EV", Some(("LARP_EXPOSURE", "1.0"))),
            ("+1.5", "+1.5 EV", Some(("LARP_EXPOSURE", "1.5"))),
        ],
    },
    OptionDef {
        key: "vibrance",
        label: "Color Vibrance",
        default: "off",
        about: "Boosts or softens color saturation cleanly without clipping highlights.",
        values: &[
            ("-0.3", "-0.30 (Muted)", Some(("LARP_VIBRANCE", "-0.3"))),
            ("-0.15", "-0.15 (Soft)", Some(("LARP_VIBRANCE", "-0.15"))),
            ("off", "Off", None),
            ("0.15", "+0.15 (Subtle)", Some(("LARP_VIBRANCE", "0.15"))),
            ("0.3", "+0.30 (Rich)", Some(("LARP_VIBRANCE", "0.3"))),
            ("0.5", "+0.50 (Vivid)", Some(("LARP_VIBRANCE", "0.5"))),
        ],
    },
    OptionDef {
        key: "vignette",
        label: "Edge Vignette",
        default: "on",
        about: "Controls darkening around the edges of the screen. Changing this re-translates vignette shaders once.",
        values: &[
            ("on", "On", None),
            ("off", "Off", Some(("LARP_NO_VIGNETTE", "1"))),
        ],
    },
    OptionDef {
        key: "screen_overlay",
        label: "Screen Overlay Effects",
        default: "on",
        about: "Controls full-screen overlay textures blended over the image. Changing this re-translates affected shaders once.",
        values: &[
            ("on", "On", None),
            ("off", "Off", Some(("LARP_NO_SCREEN_OVERLAY", "1"))),
        ],
    },
    OptionDef {
        key: "lens_flare",
        label: "Lens Flare",
        default: "on",
        about: "Controls lens ghosts, halos, and star streaks from bright lights. Changing this re-translates flare shaders once.",
        values: &[
            ("on", "On", None),
            ("off", "Off", Some(("LARP_NO_LENS_FLARE", "1"))),
        ],
    },
    OptionDef {
        key: "depth_of_field",
        label: "Depth of Field",
        default: "on",
        about: "Controls near/far background blur. Turn Off to keep the entire scene sharp.",
        values: &[
            ("on", "On", None),
            ("off", "Off (Always Sharp)", Some(("LARP_NO_DOF", "1"))),
        ],
    },
    // --- Controls & Input ---
    OptionDef {
        key: "controls_profile",
        label: "Keyboard Mapping",
        default: "default",
        about: "Traditional keyboard mapping as seen in other games (Alternative Controls), or Default (uses standard layout and controls.ini).",
        values: &[
            ("default", "Default", None),
            ("alternative", "Alternative Controls", Some(("LARP_CONTROLS_PROFILE", "alternative"))),
        ],
    },
    OptionDef {
        key: "mouse_look",
        label: "Mouse Look Mode",
        default: "direct",
        about: "1:1 Camera turns smoothly with direct mouse movement; Right Stick emulates analog stick input.",
        values: &[
            ("direct", "1:1 Direct Camera", None),
            ("stick", "Analog Stick Emulation", Some(("LARP_MOUSE_MODE", "stick"))),
        ],
    },
    OptionDef {
        key: "mouse_smooth",
        label: "Mouse Anti-Judder",
        default: "auto",
        about: "Lossless adaptive anti-judder filter (LarpCeption) that removes micro-judder on slow pans while keeping 0 ms lag on fast flicks and reversals. Set Off for pure raw per-frame counts.",
        values: &[
            ("auto", "Auto (Lossless Anti-Judder)", Some(("LARP_MOUSE_SMOOTH", "auto"))),
            ("off", "Off (Pure Raw Counts)", Some(("LARP_MOUSE_SMOOTH", "off"))),
        ],
    },
    OptionDef {
        key: "mouse_sensitivity",
        label: "Mouse Sensitivity",
        default: "default",
        about: "Mouse camera turn speed multiplier (overridden by controls.ini if configured there).",
        values: &[
            ("0.25", "0.25x", Some(("LARP_MOUSE_SENS", "0.25"))),
            ("0.5", "0.50x", Some(("LARP_MOUSE_SENS", "0.5"))),
            ("0.75", "0.75x", Some(("LARP_MOUSE_SENS", "0.75"))),
            ("default", "1.00x (Default)", None),
            ("1.25", "1.25x", Some(("LARP_MOUSE_SENS", "1.25"))),
            ("1.5", "1.50x", Some(("LARP_MOUSE_SENS", "1.5"))),
            ("2", "2.00x", Some(("LARP_MOUSE_SENS", "2"))),
            ("3", "3.00x", Some(("LARP_MOUSE_SENS", "3"))),
        ],
    },
    OptionDef {
        key: "mouse_invert",
        label: "Invert Mouse Y",
        default: "off",
        about: "Inverts vertical mouse look axis.",
        values: &[
            ("off", "Off", None),
            ("on", "On", Some(("LARP_MOUSE_INVERT_Y", "1"))),
        ],
    },
    OptionDef {
        key: "vehicle_camera",
        label: "Vehicle Camera Centering",
        default: "auto",
        about: "Controls camera re-centering behind vehicles while driving with mouse.",
        values: &[
            ("auto", "Center After 1.5s", None),
            ("off", "Stay Where Turned", Some(("LARP_VEHICLE_AUTO_CENTER", "off"))),
            ("on", "Game Default", Some(("LARP_VEHICLE_AUTO_CENTER", "on"))),
        ],
    },
    OptionDef {
        key: "prompts",
        label: "On-Screen Button Prompts",
        default: "auto",
        about: "Chooses which button icons appear on screen. Auto switches dynamically between Keyboard keys, PlayStation, and Xbox prompts.",
        values: &[
            ("auto", "Auto-Detect", Some(("LARP_PROMPTS", "auto"))),
            ("keys", "Keyboard Key Caps", Some(("LARP_PROMPTS", "keys"))),
            ("playstation", "PlayStation Icons", Some(("LARP_PROMPTS", "playstation"))),
            ("xbox", "Xbox Icons", Some(("LARP_PROMPTS", "xbox"))),
        ],
    },
    OptionDef {
        key: "ds_triggers",
        label: "DualSense Adaptive Triggers",
        default: "auto",
        about: "Controls adaptive trigger resistance and feedback on PlayStation DualSense controllers.",
        values: &[
            ("auto", "Auto", None),
            ("on", "On", Some(("LARP_DS_TRIGGERS", "1"))),
            ("off", "Off", Some(("LARP_DS_TRIGGERS", "0"))),
        ],
    },
    OptionDef {
        key: "ds_lightbar",
        label: "DualSense Light Bar",
        default: "default",
        about: "Sets the light bar color on DualSense / DualShock 4 controllers.",
        values: &[
            ("default", "Default", None),
            ("red", "Red", Some(("LARP_DS_LIGHTBAR", "red"))),
            ("amber", "Amber", Some(("LARP_DS_LIGHTBAR", "amber"))),
            ("white", "White", Some(("LARP_DS_LIGHTBAR", "white"))),
            ("magenta", "Magenta", Some(("LARP_DS_LIGHTBAR", "magenta"))),
            ("off", "Off", Some(("LARP_DS_LIGHTBAR", "off"))),
        ],
    },
];

pub fn def(key: &str) -> Option<&'static OptionDef> {
    OPTIONS.iter().find(|o| o.key == key)
}

pub fn default_of(key: &str) -> &'static str {
    if let Some(o) = def(key) {
        return o.default;
    }
    match key {
        "monitor" => "main",
        "cache_dir" | "data_dir" | "dlss_dir" | "fsr_dir" => "default",
        _ => "default",
    }
}

pub struct Ini {
    pub path: PathBuf,
    lines: Vec<String>,
    crlf: bool,
    bom: bool,
}

fn comment_at(line: &str) -> usize {
    line.find([';', '#']).unwrap_or(line.len())
}

fn parse(line: &str) -> Option<(String, Option<String>)> {
    let code = line[..comment_at(line)].trim();
    if code.is_empty() {
        return None;
    }
    match code.split_once('=') {
        Some((k, v)) => Some((k.trim().to_ascii_lowercase(), Some(v.trim().trim_matches('"').to_owned()))),
        None => Some((code.to_ascii_lowercase(), None)),
    }
}

fn split_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned()).collect();
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

const DEFAULT_TEMPLATE: &str = "\
; LARP-RR Launcher Configuration (options.ini)
; Managed by larp-rr.exe — manual edits and comments are preserved.

frame_rate = 60
resolution = default
display_mode = borderless
warm_up = all
stream_budget = default
shared_gpu_memory = auto
texture_cache_cap = off
";

impl Ini {
    pub fn load(path: &Path) -> Self {
        match std::fs::read(path) {
            Ok(bytes) => {
                let bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
                let text = String::from_utf8_lossy(if bom { &bytes[3..] } else { &bytes }).into_owned();
                let crlf = text.contains("\r\n") || !text.contains('\n');
                Self { path: path.to_owned(), lines: split_lines(&text), crlf, bom }
            }
            Err(_) => Self { path: path.to_owned(), lines: split_lines(DEFAULT_TEMPLATE), crlf: true, bom: false },
        }
    }

    pub fn get(&self, key: &str) -> String {
        self.lines
            .iter()
            .filter_map(|l| parse(l))
            .filter(|(k, _)| k == key)
            .filter_map(|(_, v)| v)
            .last()
            .unwrap_or_else(|| default_of(key).to_owned())
    }

    pub fn set(&mut self, key: &str, value: &str) -> std::io::Result<()> {
        let at = self.lines.iter().rposition(|l| parse(l).is_some_and(|(k, v)| k == key && v.is_some()));
        match at {
            Some(i) => {
                let line = &self.lines[i];
                let cut = comment_at(line);
                let (code, comment) = line.split_at(cut);
                let eq = code.find('=').unwrap_or(code.len());
                let after = &code[eq + 1..];
                let lead = &after[..after.len() - after.trim_start().len()];
                let trail = if comment.is_empty() { "" } else { &after[after.trim_end().len()..] };
                let quoted = after.trim().starts_with('"');
                let v = if quoted { format!("\"{value}\"") } else { value.to_owned() };
                let lead = if lead.is_empty() { " " } else { lead };
                self.lines[i] = format!("{}={lead}{v}{trail}{comment}", &code[..eq]);
            }
            None => self.lines.push(format!("{key} = {value}")),
        }
        self.save()
    }

    fn save(&mut self) -> std::io::Result<()> {
        let end = if self.crlf { "\r\n" } else { "\n" };
        let mut text = String::new();
        if self.bom {
            text.push('\u{FEFF}');
        }
        for l in &self.lines {
            text.push_str(l);
            text.push_str(end);
        }
        let tmp = self.path.with_extension("ini.tmp");
        std::fs::write(&tmp, text.as_bytes())?;
        std::fs::rename(&tmp, &self.path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
        Ok(())
    }

    /// Collects all `LARP_*` environment variables corresponding to current `options.ini` values.
    /// Note: `LARP_ALIAS_SHARE` is ONLY included if the user explicitly set `shared_gpu_memory`
    /// to `on` or `off` (default `auto` leaves it unset).
    pub fn build_env(&self, root: &Path, bin_dir: &Path) -> Vec<(String, String)> {
        let mut envs: Vec<(String, String)> = Vec::new();
        let mut set_env = |k: &str, v: String| {
            if let Some(existing) = envs.iter_mut().find(|(ek, _)| ek == k) {
                existing.1 = v;
            } else {
                envs.push((k.to_owned(), v));
            }
        };

        // Default local folders under the install root (matches CNF-Larp layout).
        let resolve_dir = |key: &str, default_path: PathBuf| -> Option<PathBuf> {
            let val = self.get(key);
            if val.eq_ignore_ascii_case("none") {
                return None;
            }
            if val.eq_ignore_ascii_case("default") || val.is_empty() {
                return Some(default_path);
            }
            let p = PathBuf::from(&val);
            Some(if p.is_absolute() { p } else { root.join(p) })
        };

        if let Some(p) = resolve_dir("cache_dir", root.join("cache")) {
            let _ = std::fs::create_dir_all(&p);
            set_env("LARP_CACHE_DIR", p.display().to_string());
        }
        if let Some(p) = resolve_dir("data_dir", root.join("data")) {
            let _ = std::fs::create_dir_all(&p);
            set_env("LARP_DATA_DIR", p.display().to_string());
        }
        if let Some(p) = resolve_dir("dlss_dir", bin_dir.join("dlss"))
            && p.is_dir()
        {
            set_env("LARP_DLSS_PATH", p.display().to_string());
        }
        if let Some(p) = resolve_dir("fsr_dir", bin_dir.join("fsr"))
            && p.is_dir()
        {
            set_env("LARP_FSR_PATH", p.display().to_string());
        }

        let monitor = self.get("monitor");
        if !monitor.eq_ignore_ascii_case("main") && !monitor.is_empty() {
            set_env("LARP_MONITOR", monitor);
        }

        for opt in OPTIONS {
            let cur = self.get(opt.key);
            if let Some((_, _, Some((ek, ev)))) = opt.values.iter().find(|(v, _, _)| v.eq_ignore_ascii_case(&cur)) {
                set_env(ek, (*ev).to_owned());
            }
        }
        if self.get("pipeline_compile").eq_ignore_ascii_case("sync") {
            set_env("LARP_PIPE_SKIP", "off".to_owned());
        }

        envs
    }
}
