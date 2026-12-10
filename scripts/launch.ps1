# Starts the game with larp-rr (bin\larp.exe or bin\bandaid.exe in a release, target\release\bandaid.exe
# in a source tree), in its window, and waits for it to end. Started by series-x.cmd (the game sees an
# Xbox Series X) and series-s.cmd (which passes -SeriesS); both hand on -Intro, which keeps the intro video.
#
# The game's program is read from game-dir.txt (configure.cmd or larp-rr.exe writes it), the rest from
# options.ini, both in this folder, at each launch. The log is logs\play.log here (written anew at each
# launch). Cache and save data default to cache\ and data\ in this folder (matching larp-rr.exe).
param([switch]$Intro, [switch]$SeriesS)
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $PSScriptRoot

# Locate the executable: bin\larp.exe or bin\bandaid.exe in a release, target\release\ in a source tree.
$exe = $null
foreach ($candidate in @(
    (Join-Path $PSScriptRoot 'larp.exe'),
    (Join-Path $PSScriptRoot 'bandaid.exe'),
    (Join-Path $here 'target\release\bandaid.exe'),
    (Join-Path $here 'target\release\larp.exe')
)) {
    if (Test-Path $candidate -PathType Leaf) { $exe = $candidate; break }
}
if (-not $exe) { throw "no larp.exe or bandaid.exe found beside $PSScriptRoot or in target\release: build it first (cargo build --release -p larp)" }

$core = Join-Path (Split-Path -Parent $exe) 'D3D12\D3D12Core.dll'
if (-not (Test-Path $core)) { throw "no ${core}: run configure.cmd (it puts the D3D12 runtime there, scripts\agility.ps1)" }

# Resolve game-dir.txt: supports either a full .exe path (written by configure.cmd / larp-rr.exe)
# or a folder path containing the game's executable.
$gameFile = Join-Path $here 'game-dir.txt'
if (-not (Test-Path $gameFile)) { throw 'no game-dir.txt: run configure.cmd or larp-rr.exe first' }
$raw = (Get-Content $gameFile -TotalCount 1)
if ($null -eq $raw) { throw 'game-dir.txt is empty: run configure.cmd or larp-rr.exe again' }
$title = $raw.Trim([char]0xFEFF).Trim().Trim('"')
if (Test-Path $title -PathType Container) {
    $preferred = Join-Path $title 'game_scarlett_master.exe'
    if (Test-Path $preferred -PathType Leaf) {
        $title = $preferred
    } else {
        $programs = @(Get-ChildItem $title -Filter *.exe -File)
        if ($programs.Count -ne 1) { throw "not one .exe in ${title}: run configure.cmd again" }
        $title = $programs[0].FullName
    }
}
if (-not (Test-Path $title -PathType Leaf)) { throw "no game at ${title}: run configure.cmd or larp-rr.exe again" }

# options.ini: `key = value` lines, `;` or `#` starts a comment. Missing keys keep defaults below.
$ini = Join-Path $here 'options.ini'
$opt = @{
    frame_rate = '60'
    stream_budget = 'default'
    warm_up = 'used'
    mfg_unlocker = 'off'
    resolution = 'default'
    display_mode = 'default'
    monitor = 'main'
    priority = 'normal'
    ds_triggers = 'auto'
    ds_lightbar = 'default'
    cache_dir = 'default'
    data_dir = 'default'
    dlss_dir = 'default'
    fsr_dir = 'default'
    shared_gpu_memory = 'auto'
}

# Table of options shared with larp-rr.exe (apps\larp-rr\src\ini.rs) and bandaid-launcher.
$extra = [ordered]@{
    pipeline_compile = @{ default = 'async'; values = @('async', 'safe', 'sync'); sets = @{ 'safe' = @('LARP_COMPILE_ASYNC', 'off'); 'sync' = @('LARP_COMPILE_ASYNC', 'off', 'LARP_PIPE_SKIP', 'off') } }
    extra_cpu_opt = @{ default = 'off'; values = @('off', 'on'); sets = @{ 'on' = @('LARP_EXTRA_CPU_OPT', '1') } }
    vsync = @{ default = 'off'; values = @('off', 'no-tearing', 'on'); sets = @{ 'no-tearing' = @('LARP_VSYNC', 'no-tearing'); 'on' = @('LARP_VSYNC', 'on') } }
    first_person = @{ default = 'default'; values = @('default', 'off', 'on'); sets = @{ 'off' = @('LARP_FIRST_PERSON', '0'); 'on' = @('LARP_FIRST_PERSON', '1') } }
    hdr = @{ default = 'off'; values = @('off', 'on'); sets = @{ 'on' = @('LARP_HDR', '1') } }
    hud_placement = @{ default = 'default'; values = @('default', 'centered', 'edges'); sets = @{ 'centered' = @('LARP_HUD_PLACEMENT', 'centered'); 'edges' = @('LARP_HUD_PLACEMENT', 'screen edges') } }
    hud_scale = @{ default = 'default'; values = @('default', '50%', '75%', '100%', '125%', '150%'); sets = @{ '50%' = @('LARP_HUD_SCALE', '50%'); '75%' = @('LARP_HUD_SCALE', '75%'); '100%' = @('LARP_HUD_SCALE', '100%'); '125%' = @('LARP_HUD_SCALE', '125%'); '150%' = @('LARP_HUD_SCALE', '150%') } }
    upscaler = @{ default = 'default'; values = @('default', 'dlss', 'dlss-rr', 'fsr', 'dittosr', 'off'); sets = @{ 'dlss' = @('LARP_UPSCALER', 'dlss'); 'dlss-rr' = @('LARP_UPSCALER', 'dlss-rr'); 'fsr' = @('LARP_UPSCALER', 'fsr'); 'dittosr' = @('LARP_UPSCALER', 'dittosr'); 'off' = @('LARP_UPSCALER', 'off') } }
    upscaler_quality = @{ default = 'default'; values = @('default', 'dlaa', 'ultra-quality', 'quality', 'balanced', 'performance', 'ultra-performance'); sets = @{ 'dlaa' = @('LARP_UPSCALER_SCALE', '1'); 'ultra-quality' = @('LARP_UPSCALER_SCALE', '0.77'); 'quality' = @('LARP_UPSCALER_SCALE', '0.6667'); 'balanced' = @('LARP_UPSCALER_SCALE', '0.58'); 'performance' = @('LARP_UPSCALER_SCALE', '0.5'); 'ultra-performance' = @('LARP_UPSCALER_SCALE', '0.3334') } }
    dlss_rr = @{ default = 'default'; values = @('default', 'on', 'off'); sets = @{ 'on' = @('LARP_DLSS_RR', '1'); 'off' = @('LARP_DLSS_RR', '0') } }
    rr_model = @{ default = 'default'; values = @('default', 'd', 'e', 'f'); sets = @{ 'd' = @('LARP_DLSS_RR_PRESET', 'D'); 'e' = @('LARP_DLSS_RR_PRESET', 'E'); 'f' = @('LARP_DLSS_RR_PRESET', 'F') } }
    rr_hit_distance = @{ default = 'default'; values = @('default', 'on', 'off'); sets = @{ 'on' = @('LARP_DLSS_RR_HIT_DIST', '1'); 'off' = @('LARP_DLSS_RR_HIT_DIST', '0') } }
    rr_rt_denoiser = @{ default = 'default'; values = @('default', 'stock', 'blend_75', 'blend_50'); sets = @{ 'stock' = @('LARP_DLSS_RR_RT_BLEND', '1.0'); 'blend_75' = @('LARP_DLSS_RR_RT_BLEND', '0.75'); 'blend_50' = @('LARP_DLSS_RR_RT_BLEND', '0.50') } }
    rr_shadow_denoiser = @{ default = 'default'; values = @('default', 'stock', 'bypass'); sets = @{ 'stock' = @('LARP_DLSS_RR_SHADOW_BYPASS', '0'); 'bypass' = @('LARP_DLSS_RR_SHADOW_BYPASS', '1') } }
    sharpening = @{ default = 'default'; values = @('default', 'off', '0.1', '0.2', '0.3', '0.4', '0.5', '0.6', '0.7', '0.8', '0.9', '1'); sets = @{ 'off' = @('LARP_SHARPENING', 'off'); '0.1' = @('LARP_SHARPENING', '0.1'); '0.2' = @('LARP_SHARPENING', '0.2'); '0.3' = @('LARP_SHARPENING', '0.3'); '0.4' = @('LARP_SHARPENING', '0.4'); '0.5' = @('LARP_SHARPENING', '0.5'); '0.6' = @('LARP_SHARPENING', '0.6'); '0.7' = @('LARP_SHARPENING', '0.7'); '0.8' = @('LARP_SHARPENING', '0.8'); '0.9' = @('LARP_SHARPENING', '0.9'); '1' = @('LARP_SHARPENING', '1') } }
    luma_sharpen = @{ default = 'off'; values = @('off', '0.2', '0.4', '0.65', '0.8', '1.0'); sets = @{ '0.2' = @('LARP_LUMASHARPEN', '0.2'); '0.4' = @('LARP_LUMASHARPEN', '0.4'); '0.65' = @('LARP_LUMASHARPEN', '0.65'); '0.8' = @('LARP_LUMASHARPEN', '0.8'); '1.0' = @('LARP_LUMASHARPEN', '1.0') } }
    frame_generation = @{ default = 'default'; values = @('default', 'off', '2x', '3x', '4x'); sets = @{ 'off' = @('LARP_FRAME_GENERATION', 'off'); '2x' = @('LARP_FRAME_GENERATION', '2x'); '3x' = @('LARP_FRAME_GENERATION', '3x'); '4x' = @('LARP_FRAME_GENERATION', '4x') } }
    frame_generator = @{ default = 'default'; values = @('default', 'dlss', 'fsr', 'mvfg', 'ditto', 'skodar'); sets = @{ 'dlss' = @('LARP_FRAME_GENERATOR', 'dlss'); 'fsr' = @('LARP_FRAME_GENERATOR', 'fsr'); 'mvfg' = @('LARP_FRAME_GENERATOR', 'mvfg'); 'ditto' = @('LARP_FRAME_GENERATOR', 'ditto'); 'skodar' = @('LARP_FRAME_GENERATOR', 'skodar') } }
    fg_backend = @{ default = 'native'; values = @('native', 'streamline'); sets = @{ 'streamline' = @('LARP_FG_BACKEND', 'streamline') } }
    texture_cache_cap = @{ default = 'off'; values = @('off', 'auto', '256', '512', '1024', '1536', '2048', '3072', '4096'); sets = @{ 'auto' = @('LARP_KEPT_AUTO_CAP', '1'); '256' = @('LARP_KEPT_BYTES_MB', '256'); '512' = @('LARP_KEPT_BYTES_MB', '512'); '1024' = @('LARP_KEPT_BYTES_MB', '1024'); '1536' = @('LARP_KEPT_BYTES_MB', '1536'); '2048' = @('LARP_KEPT_BYTES_MB', '2048'); '3072' = @('LARP_KEPT_BYTES_MB', '3072'); '4096' = @('LARP_KEPT_BYTES_MB', '4096') } }
    tex_block_mb = @{ default = 'default'; values = @('default', 'auto', '32', '128'); sets = @{ 'auto' = @('LARP_TEX_BLOCK_MB', 'auto'); '32' = @('LARP_TEX_BLOCK_MB', '32'); '128' = @('LARP_TEX_BLOCK_MB', '128') } }
    card_reserve_mb = @{ default = 'default'; values = @('default', '256', '512', '1024'); sets = @{ '256' = @('LARP_CARD_RESERVE_MB', '256'); '512' = @('LARP_CARD_RESERVE_MB', '512'); '1024' = @('LARP_CARD_RESERVE_MB', '1024') } }
    texture_detail = @{ default = 'default'; values = @('default', 'full', '1-down', '2-down'); sets = @{ 'full' = @('LARP_TEXTURE_DETAIL', '0'); '1-down' = @('LARP_TEXTURE_DETAIL', '1'); '2-down' = @('LARP_TEXTURE_DETAIL', '2') } }
    driver_cache_trim = @{ default = 'on'; values = @('on', 'off'); sets = @{ 'on' = @('LARP_DRIVER_CACHE_TRIM', '1'); 'off' = @('LARP_DRIVER_CACHE_TRIM', 'off') } }
    backbuffer_budget = @{ default = 'fit'; values = @('fit', 'off'); sets = @{ 'fit' = @('LARP_BACKBUFFER_BUDGET', 'fit'); 'off' = @('LARP_BACKBUFFER_BUDGET', 'off') } }
    rt_struct_cache = @{ default = 'off'; values = @('off', 'on'); sets = @{ 'on' = @('LARP_RT_STRUCT_CACHE', '1') } }
    arena_keep = @{ default = '256'; values = @('256', '0', '128', '512'); sets = @{ '256' = @('LARP_ARENA_KEEP', '256'); '0' = @('LARP_ARENA_KEEP', 'off'); '128' = @('LARP_ARENA_KEEP', '128'); '512' = @('LARP_ARENA_KEEP', '512') } }
    nv_user_zero = @{ default = 'auto'; values = @('auto', 'on', 'off'); sets = @{ 'on' = @('LARP_NV_USER_ZERO', '1'); 'off' = @('LARP_NV_USER_ZERO', '0') } }
    exposure = @{ default = 'default'; values = @('default', '-2.0', '-1.5', '-1.0', '-0.75', '-0.5', '-0.25', '0.0', '+0.25', '+0.5', '+0.75', '+1.0', '+1.5', '+2.0'); sets = @{ '-2.0' = @('LARP_EXPOSURE', '-2.0'); '-1.5' = @('LARP_EXPOSURE', '-1.5'); '-1.0' = @('LARP_EXPOSURE', '-1.0'); '-0.75' = @('LARP_EXPOSURE', '-0.75'); '-0.5' = @('LARP_EXPOSURE', '-0.5'); '-0.25' = @('LARP_EXPOSURE', '-0.25'); '0.0' = @('LARP_EXPOSURE', '0.0'); '+0.25' = @('LARP_EXPOSURE', '0.25'); '+0.5' = @('LARP_EXPOSURE', '0.5'); '+0.75' = @('LARP_EXPOSURE', '0.75'); '+1.0' = @('LARP_EXPOSURE', '1.0'); '+1.5' = @('LARP_EXPOSURE', '1.5'); '+2.0' = @('LARP_EXPOSURE', '2.0') } }
    vibrance = @{ default = 'off'; values = @('-0.3', '-0.15', 'off', '0.15', '0.3', '0.5'); sets = @{ '-0.3' = @('LARP_VIBRANCE', '-0.3'); '-0.15' = @('LARP_VIBRANCE', '-0.15'); '0.15' = @('LARP_VIBRANCE', '0.15'); '0.3' = @('LARP_VIBRANCE', '0.3'); '0.5' = @('LARP_VIBRANCE', '0.5') } }
    vignette = @{ default = 'on'; values = @('on', 'off'); sets = @{ 'off' = @('LARP_NO_VIGNETTE', '1') } }
    screen_overlay = @{ default = 'on'; values = @('on', 'off'); sets = @{ 'off' = @('LARP_NO_SCREEN_OVERLAY', '1') } }
    lens_flare = @{ default = 'on'; values = @('on', 'off'); sets = @{ 'off' = @('LARP_NO_LENS_FLARE', '1') } }
    depth_of_field = @{ default = 'on'; values = @('on', 'off'); sets = @{ 'off' = @('LARP_NO_DOF', '1') } }
    controls_profile = @{ default = 'default'; values = @('default', 'alternative'); sets = @{ 'alternative' = @('LARP_CONTROLS_PROFILE', 'alternative') } }
    mouse_look = @{ default = 'direct'; values = @('direct', 'stick'); sets = @{ 'stick' = @('LARP_MOUSE_MODE', 'stick') } }
    mouse_smooth = @{ default = 'auto'; values = @('auto', 'off'); sets = @{ 'auto' = @('LARP_MOUSE_SMOOTH', 'auto'); 'off' = @('LARP_MOUSE_SMOOTH', 'off') } }
    mouse_sensitivity = @{ default = 'default'; values = @('0.1', '0.25', '0.5', '0.75', 'default', '1.25', '1.5', '2', '3'); sets = @{ '0.1' = @('LARP_MOUSE_SENS', '0.1'); '0.25' = @('LARP_MOUSE_SENS', '0.25'); '0.5' = @('LARP_MOUSE_SENS', '0.5'); '0.75' = @('LARP_MOUSE_SENS', '0.75'); '1.25' = @('LARP_MOUSE_SENS', '1.25'); '1.5' = @('LARP_MOUSE_SENS', '1.5'); '2' = @('LARP_MOUSE_SENS', '2'); '3' = @('LARP_MOUSE_SENS', '3') } }
    mouse_invert = @{ default = 'off'; values = @('off', 'on'); sets = @{ 'on' = @('LARP_MOUSE_INVERT_Y', '1') } }
    vehicle_camera = @{ default = 'auto'; values = @('auto', 'off', 'on'); sets = @{ 'off' = @('LARP_VEHICLE_AUTO_CENTER', 'off'); 'on' = @('LARP_VEHICLE_AUTO_CENTER', 'on') } }
    prompts = @{ default = 'auto'; values = @('auto', 'keys', 'playstation', 'xbox'); sets = @{ 'auto' = @('LARP_PROMPTS', 'auto'); 'keys' = @('LARP_PROMPTS', 'keys'); 'playstation' = @('LARP_PROMPTS', 'playstation'); 'xbox' = @('LARP_PROMPTS', 'xbox') } }
    movies = @{ default = 'play'; values = @('play', 'logos', 'all'); sets = @{ 'logos' = @('LARP_SKIP_BINK', '1'); 'all' = @('LARP_SKIP_BINK', 'all') } }
    trainer = @{ default = 'on'; values = @('on', 'off'); sets = @{ 'on' = @('LARP_TRAINER', '1') } }
    log_level = @{ default = 'full'; values = @('full', 'warnings'); sets = @{ 'warnings' = @('LARP_LOG', 'warn') } }
}
foreach ($k in $extra.Keys) { $opt[$k] = $extra[$k].default }

if (Test-Path $ini) {
    foreach ($line in Get-Content $ini) {
        $t = ($line -replace '[;#].*$', '').Trim()
        if (-not $t) { continue }
        $parts = $t -split '=', 2
        if ($parts.Count -lt 2) { continue }
        $k = $parts[0].Trim().ToLowerInvariant()
        $v = $parts[1].Trim().Trim('"')
        if (-not $opt.ContainsKey($k)) {
            Write-Host "options.ini: ignoring unknown option '$k'"
            continue
        }
        $opt[$k] = $v
    }
}

foreach ($k in $extra.Keys) {
    if ($opt[$k].ToLowerInvariant() -notin $extra[$k].values) {
        throw "${ini}: $k is one of $($extra[$k].values -join ', '), not $($opt[$k])"
    }
}
if ($opt['frame_rate'] -notin '30', '40', '60') {
    throw "${ini}: frame_rate is 30, 40 or 60, not $($opt['frame_rate'])"
}
if ($opt['stream_budget'] -notmatch '^(default|[1-9][0-9]{0,6})$') {
    throw "${ini}: stream_budget is default or a number of MB (as 2000), not $($opt['stream_budget'])"
}
if ($opt['monitor'] -notmatch '^(main|[1-9][0-9]?)$') {
    throw "${ini}: monitor is main or a display's number (as 2), not $($opt['monitor'])"
}
if ($opt['priority'] -notin 'normal', 'above', 'high') {
    throw "${ini}: priority is normal, above or high, not $($opt['priority'])"
}
if ($opt['ds_triggers'] -notin 'auto', 'on', 'off') {
    throw "${ini}: ds_triggers is auto, on or off, not $($opt['ds_triggers'])"
}
if ($opt['ds_lightbar'] -notin 'default', 'red', 'amber', 'white', 'magenta', 'off') {
    throw "${ini}: ds_lightbar is default, red, amber, white, magenta or off, not $($opt['ds_lightbar'])"
}
if ($opt['display_mode'] -notin 'default', 'window', 'borderless') {
    throw "${ini}: display_mode is default, window or borderless, not $($opt['display_mode'])"
}
if ($opt['mfg_unlocker'] -notin 'off', 'on') {
    throw "${ini}: mfg_unlocker is off or on, not $($opt['mfg_unlocker'])"
}
if ($opt['warm_up'] -notin 'used', 'all') {
    throw "${ini}: warm_up is used or all, not $($opt['warm_up'])"
}
if ($opt['resolution'] -notmatch '^(default|[1-9][0-9]{2,4}x[1-9][0-9]{2,4})$') {
    throw "${ini}: resolution is default or a size (as 1920x1080), not $($opt['resolution'])"
}

# Bandaid CPU/GPU optimization switches: no stray LARP_ vars taken over from the calling shell.
Get-ChildItem env:LARP_* -ErrorAction SilentlyContinue | ForEach-Object { Remove-Item "env:$($_.Name)" }
$switches = [ordered]@{
    LARP_PERF_OVERLAY = '1'; LARP_DEFER = '1'; LARP_DEFER_WORKERS = '8'; LARP_INSN_RECORD = '1'
    LARP_D3D12_BACKGROUND = '0'; LARP_PATCH_CLZERO = '1'; LARP_FEED_COPY = 'unlocked'; LARP_HEAP_LOOKS = 'lean'
    LARP_HEAP_AHEAD = '1'; LARP_FEED_SEND = 'prepared'; LARP_TRIM = '1'; LARP_QOS = 'high'
    LARP_REPLAY = 'lean'; LARP_EXEC_BATCH = '1'; LARP_OPUS = 'lib'; LARP_INFLATE = 'libdeflate'
    LARP_PIECES = 'fast'; LARP_PIECES_TAKE = 'apart'; LARP_TEX_AHEAD = '1'; LARP_OVERLAY_THREAD = '1'
    LARP_CHAIN_PRIO = 'title'; LARP_LOCK_BOOST = '1'; LARP_CORES = 'smt'; LARP_XLATE_PLACE = 'slow-first'
    LARP_NO_BOOST = '1'; LARP_ARENA_KEEP = '256'; LARP_HOST_DEDUPE = '1'; LARP_EXEC_HELP = '1'
    LARP_COPY_FAST = '1'; LARP_VIEW_LEAKS = '1'; LARP_VIEW_FINISH_GUARD = '1'; LARP_AUDIO_MIX_UNLOCK = '1'
    LARP_APU_AHEAD = '1'; LARP_DSP_AHEAD = '1'; LARP_MADE_YIELD = '1'; LARP_CARD_MARKS = 'lists'
    LARP_MESH_WARM = '1'; LARP_PIPE_SKIP = 'wide'; LARP_COMPILE_ASYNC = '1'; LARP_INPLACE = '1'; LARP_CONTROLS = 'mnk'
    LARP_MOUSE_THREAD = '1'; LARP_MENU = 'imgui'; LARP_AUDIO_HELPER = 'fast'; LARP_WARM = 'used'; LARP_BACKBUFFER_BUDGET = 'fit'; LARP_DRIVER_CACHE_TRIM = '1'
    LARP_COPY_SLABS = '1'; LARP_ONE_MAKER = '1'; LARP_BUFFER_AHEAD = '1'; LARP_PLANE_COMPOSITE = '1'; LARP_HEAP_COPY_COMPACT = '1'
}
foreach ($k in $switches.Keys) { Set-Item "env:$k" $switches[$k] }

# Resolve local directories (matching larp-rr.exe defaults: cache\, data\, bin\dlss, bin\fsr).
$binDir = Split-Path -Parent $exe
$cacheDir = if ($opt['cache_dir'] -eq 'default') { Join-Path $here 'cache' } elseif ($opt['cache_dir'] -eq 'none') { $null } elseif ([IO.Path]::IsPathRooted($opt['cache_dir'])) { $opt['cache_dir'] } else { Join-Path $here $opt['cache_dir'] }
$dataDir  = if ($opt['data_dir']  -eq 'default') { Join-Path $here 'data'  } elseif ($opt['data_dir']  -eq 'none') { $null } elseif ([IO.Path]::IsPathRooted($opt['data_dir']))  { $opt['data_dir']  } else { Join-Path $here $opt['data_dir'] }
$dlssDir  = if ($opt['dlss_dir']  -eq 'default') { Join-Path $binDir 'dlss' } elseif ($opt['dlss_dir'] -eq 'none') { $null } elseif ([IO.Path]::IsPathRooted($opt['dlss_dir'])) { $opt['dlss_dir']  } else { Join-Path $here $opt['dlss_dir'] }
$fsrDir   = if ($opt['fsr_dir']   -eq 'default') { Join-Path $binDir 'fsr'  } elseif ($opt['fsr_dir']  -eq 'none') { $null } elseif ([IO.Path]::IsPathRooted($opt['fsr_dir']))  { $opt['fsr_dir']   } else { Join-Path $here $opt['fsr_dir'] }

if ($cacheDir) { New-Item -ItemType Directory -Force $cacheDir | Out-Null; $env:LARP_CACHE_DIR = $cacheDir }
if ($dataDir)  { New-Item -ItemType Directory -Force $dataDir  | Out-Null; $env:LARP_DATA_DIR  = $dataDir }
if ($dlssDir -and (Test-Path $dlssDir -PathType Container)) { $env:LARP_DLSS_PATH = $dlssDir }
if ($fsrDir  -and (Test-Path $fsrDir  -PathType Container)) { $env:LARP_FSR_PATH  = $fsrDir }

$env:LARP_FRAME_RATE = $opt['frame_rate']
if ($opt['warm_up'] -eq 'all') { $env:LARP_WARM = 'all' }
if ($opt['mfg_unlocker'] -eq 'on') { $env:LARP_MFG_UNLOCKER = '1' }
if ($opt['display_mode'] -in 'window', 'borderless') { $env:LARP_DISPLAY_MODE = $opt['display_mode'] }
if ($opt['monitor'] -ne 'main') { $env:LARP_MONITOR = $opt['monitor'] }
if ($opt['ds_triggers'] -eq 'on') { $env:LARP_DS_TRIGGERS = '1' } elseif ($opt['ds_triggers'] -eq 'off') { $env:LARP_DS_TRIGGERS = '0' }
if ($opt['ds_lightbar'] -ne 'default') { $env:LARP_DS_LIGHTBAR = $opt['ds_lightbar'] }
foreach ($k in $extra.Keys) {
    $set = $extra[$k].sets[$opt[$k].ToLowerInvariant()]
    for ($i = 0; $set -and $i -lt $set.Count; $i += 2) { Set-Item "env:$($set[$i])" $set[$i + 1] }
}
if ($opt['resolution'] -ne 'default') { $env:LARP_RESOLUTION = $opt['resolution'] }

$logs = Join-Path $here 'logs'
New-Item -ItemType Directory -Force $logs | Out-Null
$log = Join-Path $logs 'play.log'
Set-Location $here
$args_ = @('run', "`"$title`"", '--execute')
if ($SeriesS) { $args_ += @('--console', 'series-s') }
if ($opt['stream_budget'] -ne 'default') { $args_ += @('--stream-budget', $opt['stream_budget']) }
$args_ += '--'
if (-not $Intro) { $args_ += '-skipToIIS' }
Write-Host "game: $title, as an Xbox Series $(if ($SeriesS) { 'S' } else { 'X' })"
Write-Host "options.ini: $($opt['frame_rate']) frames a second, resolution $($opt['resolution']), stream budget $($opt['stream_budget'])"
Write-Host "cache: $(if ($env:LARP_CACHE_DIR) { $env:LARP_CACHE_DIR } else { 'default' })"
Write-Host "log:  $log"
$p = Start-Process -FilePath $exe -ArgumentList $args_ -NoNewWindow -PassThru `
    -RedirectStandardOutput $log -RedirectStandardError "$log.err"
$null = $p.Handle
if ($opt['priority'] -ne 'normal') {
    try { $p.PriorityClass = $(if ($opt['priority'] -eq 'high') { 'High' } else { 'AboveNormal' }) }
    catch { Write-Host "priority: not set ($($_.Exception.Message))" }
}
$p.WaitForExit()
Get-Content "$log.err" | Add-Content $log
Remove-Item -LiteralPath "$log.err"
Write-Host "exit $($p.ExitCode)"
exit $p.ExitCode
