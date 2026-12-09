param([switch]$CompileOnly)
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    if (!(Get-Command nvcc.exe -ErrorAction SilentlyContinue)) { throw 'CUDA Toolkit nvcc.exe not found' }
    if (!(Get-Command cl.exe -ErrorAction SilentlyContinue)) { throw 'MSVC cl.exe not found' }
    & cl.exe /nologo /std:c++17 /EHsc /O2 reference_test.cpp /Fe:reference_test.exe
    if ($LASTEXITCODE -ne 0) { throw 'CPU reference compilation failed' }
    & .\reference_test.exe
    if ($LASTEXITCODE -ne 0) { throw 'CPU reference tests failed' }
    & nvcc.exe -std=c++17 -O3 -arch=sm_89 --cudart static -Xcompiler /EHsc overdrive_examples.cu live_bounds.cu live_vram.cu -o overdrive_examples.exe
    if ($LASTEXITCODE -ne 0) { throw 'CUDA compilation failed' }
    & nvcc.exe -std=c++17 -O3 -arch=sm_89 --cudart static -Xcompiler /EHsc --shared live_bounds.cu live_vram.cu -o overdrive_live_cuda.dll
    if ($LASTEXITCODE -ne 0) { throw 'Live CUDA DLL compilation failed' }
    & nvcc.exe -std=c++17 -O3 -arch=sm_89 --cudart static -Xcompiler /EHsc vram_interop_test.cu live_vram.cu -o vram_interop_test.exe -Xlinker d3d12.lib -Xlinker dxgi.lib
    if ($LASTEXITCODE -ne 0) { throw 'Shared VRAM test compilation failed' }
    if (!$CompileOnly) {
        & .\vram_interop_test.exe
        if ($LASTEXITCODE -ne 0) { throw 'Shared VRAM hardware parity failed' }
        & .\overdrive_examples.exe
        if ($LASTEXITCODE -ne 0) { throw 'CUDA hardware validation failed' }
    }
} finally { Pop-Location }
