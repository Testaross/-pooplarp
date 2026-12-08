// SPDX-License-Identifier: GPL-3.0-or-later
// Standalone Overdrive P0 probe. No hooks or title data; no CUDA toolkit at runtime.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include <wrl/client.h>
#include <cuda.h>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <chrono>
#include <vector>
using Microsoft::WRL::ComPtr;

[[noreturn]] static void fail(const char* what, long code) {
    std::fprintf(stderr, "%s failed: 0x%08lx\n", what, static_cast<unsigned long>(code));
    // This is a disposable process, not the game. Do not unwind shared objects
    // if GPU work may still be running on either API after an error.
    std::exit(1);
}
#define DX(call) do { HRESULT hr_ = (call); if (FAILED(hr_)) fail(#call, hr_); } while (0)
#define CU(call) do { CUresult cr_ = (call); if (cr_ != CUDA_SUCCESS) fail(#call, cr_); } while (0)
#define STR0(x) #x
#define STR(x) STR0(x)
#define LOAD(name) auto p_##name = reinterpret_cast<decltype(&name)>(GetProcAddress(driver, STR(name))); \
    if (!p_##name) fail("missing " STR(name), GetLastError())

// One block per 64 KiB page, 256 lanes per block, 64 words per lane.
// Each lane accumulates differences; one block-wide OR, one flag store.
// No host readback of the compared buffers and no per-word atomics.
static const char ptx[] = R"ptx(
.version 7.0
.target sm_70
.address_size 64
.visible .entry compare_pages(
    .param .u64 old_base, .param .u64 new_base, .param .u64 flags_base
) {
    .reg .pred %p<5>;
    .reg .b32 %r<9>;
    .reg .b64 %rd<10>;
    ld.param.u64 %rd1, [old_base];
    ld.param.u64 %rd2, [new_base];
    ld.param.u64 %rd3, [flags_base];
    mov.u32 %r1, %ctaid.x;
    mov.u32 %r2, %tid.x;
    mad.lo.u32 %r3, %r1, 16384, %r2;
    mul.wide.u32 %rd4, %r3, 4;
    add.u64 %rd5, %rd1, %rd4;
    add.u64 %rd6, %rd2, %rd4;
    mov.u32 %r4, 0;
    setp.ne.u32 %p1, 0, 0;
loop:
    ld.global.u32 %r5, [%rd5];
    ld.global.u32 %r6, [%rd6];
    setp.ne.u32 %p2, %r5, %r6;
    or.pred %p1, %p1, %p2;
    add.u64 %rd5, %rd5, 1024;
    add.u64 %rd6, %rd6, 1024;
    add.u32 %r4, %r4, 1;
    setp.lt.u32 %p3, %r4, 64;
    @%p3 bra loop;
    bar.red.or.pred %p4, 0, %p1;
    setp.ne.u32 %p3, %r2, 0;
    @%p3 bra done;
    selp.u32 %r7, 1, 0, %p4;
    mul.wide.u32 %rd7, %r1, 4;
    add.u64 %rd8, %rd3, %rd7;
    st.global.u32 [%rd8], %r7;
done:
    ret;
}
)ptx";

static ComPtr<ID3D12Resource> buffer(ID3D12Device* device, UINT64 size,
                                    D3D12_HEAP_TYPE type, D3D12_HEAP_FLAGS flags,
                                    D3D12_RESOURCE_STATES state) {
    D3D12_HEAP_PROPERTIES hp{};
    hp.Type = type; hp.CreationNodeMask = hp.VisibleNodeMask = 1;
    D3D12_RESOURCE_DESC d{};
    d.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
    d.Width = size; d.Height = 1; d.DepthOrArraySize = 1; d.MipLevels = 1;
    d.SampleDesc.Count = 1; d.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    d.Flags = type == D3D12_HEAP_TYPE_DEFAULT ? D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS : D3D12_RESOURCE_FLAG_NONE;
    ComPtr<ID3D12Resource> r;
    DX(device->CreateCommittedResource(&hp, flags, &d, state, nullptr, IID_PPV_ARGS(&r)));
    return r;
}
static void transition(ID3D12GraphicsCommandList* list, ID3D12Resource* resource,
                       D3D12_RESOURCE_STATES before, D3D12_RESOURCE_STATES after) {
    D3D12_RESOURCE_BARRIER b{};
    b.Type = D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
    b.Transition.pResource = resource; b.Transition.Subresource = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
    b.Transition.StateBefore = before; b.Transition.StateAfter = after;
    list->ResourceBarrier(1, &b);
}

int main(int argc, char** argv) {
    const char* mode = argc == 2 ? argv[1] : "sparse";
    if (argc > 2 || (std::strcmp(mode, "clean") && std::strcmp(mode, "sparse") && std::strcmp(mode, "dense"))) {
        std::fprintf(stderr, "usage: overdrive-cuda-probe.exe [clean|sparse|dense]\n"); return 2;
    }
    constexpr UINT64 page = 65536, bytes = 16 * 1024 * 1024;
    constexpr unsigned pages = static_cast<unsigned>(bytes / page);
    constexpr UINT64 flag_bytes = pages * sizeof(std::uint32_t), total = 2 * bytes + page;
    HMODULE driver = LoadLibraryExW(L"nvcuda.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!driver) fail("NVIDIA driver", GetLastError());
    LOAD(cuInit); LOAD(cuDeviceGetCount); LOAD(cuDeviceGet); LOAD(cuDeviceGetLuid);
    LOAD(cuDeviceGetName); LOAD(cuDevicePrimaryCtxRetain); LOAD(cuDevicePrimaryCtxRelease);
    LOAD(cuCtxSetCurrent); LOAD(cuStreamCreate); LOAD(cuStreamSynchronize); LOAD(cuStreamDestroy);
    LOAD(cuImportExternalMemory); LOAD(cuExternalMemoryGetMappedBuffer); LOAD(cuDestroyExternalMemory);
    LOAD(cuImportExternalSemaphore); LOAD(cuWaitExternalSemaphoresAsync);
    LOAD(cuSignalExternalSemaphoresAsync); LOAD(cuDestroyExternalSemaphore);
    LOAD(cuMemFree); LOAD(cuModuleLoadData); LOAD(cuModuleGetFunction); LOAD(cuModuleUnload);
    LOAD(cuLaunchKernel); LOAD(cuEventCreate); LOAD(cuEventRecord); LOAD(cuEventElapsedTime); LOAD(cuEventDestroy);
    CU(p_cuInit(0));
    int n = 0; CU(p_cuDeviceGetCount(&n));
    ComPtr<IDXGIFactory4> factory;
    DX(CreateDXGIFactory1(IID_PPV_ARGS(&factory)));
    ComPtr<ID3D12Device> device;
    CUdevice cuda_device = 0;
    for (int i = 0; i < n; ++i) {
        CUdevice candidate; CU(p_cuDeviceGet(&candidate, i));
        LUID luid{}; unsigned int mask = 0;
        if (p_cuDeviceGetLuid(reinterpret_cast<char*>(&luid), &mask, candidate) != CUDA_SUCCESS || mask != 1) continue;
        ComPtr<IDXGIAdapter1> adapter;
        if (FAILED(factory->EnumAdapterByLuid(luid, IID_PPV_ARGS(&adapter)))) continue;
        DXGI_ADAPTER_DESC1 ad{}; DX(adapter->GetDesc1(&ad));
        if (ad.VendorId != 0x10de || (ad.Flags & DXGI_ADAPTER_FLAG_SOFTWARE)) continue;
        if (SUCCEEDED(D3D12CreateDevice(adapter.Get(), D3D_FEATURE_LEVEL_12_0, IID_PPV_ARGS(&device)))) {
            cuda_device = candidate; break;
        }
    }
    if (!device) fail("no matching single-node NVIDIA D3D12/CUDA adapter", 0);
    char gpu[256]{}; CU(p_cuDeviceGetName(gpu, sizeof(gpu), cuda_device));
    std::printf("Adapter: %s; mode: %s\n", gpu, mode);
    CUcontext ctx{}; CU(p_cuDevicePrimaryCtxRetain(&ctx, cuda_device)); CU(p_cuCtxSetCurrent(ctx));
    CUstream stream{}; CU(p_cuStreamCreate(&stream, CU_STREAM_NON_BLOCKING));
    CUmodule module{}; CU(p_cuModuleLoadData(&module, ptx));
    CUfunction kernel{}; CU(p_cuModuleGetFunction(&kernel, module, "compare_pages"));

    auto shared = buffer(device.Get(), total, D3D12_HEAP_TYPE_DEFAULT, D3D12_HEAP_FLAG_SHARED, D3D12_RESOURCE_STATE_COMMON);
    auto upload = buffer(device.Get(), total, D3D12_HEAP_TYPE_UPLOAD, D3D12_HEAP_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    auto readback = buffer(device.Get(), flag_bytes, D3D12_HEAP_TYPE_READBACK, D3D12_HEAP_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    HANDLE memory_handle{};
    DX(device->CreateSharedHandle(shared.Get(), nullptr, GENERIC_ALL, nullptr, &memory_handle));
    const auto desc = shared->GetDesc();
    const auto info = device->GetResourceAllocationInfo(0, 1, &desc);
    if (info.SizeInBytes == UINT64_MAX || info.SizeInBytes < total) fail("resource allocation size", 0);
    CUDA_EXTERNAL_MEMORY_HANDLE_DESC mem{};
    mem.type = CU_EXTERNAL_MEMORY_HANDLE_TYPE_D3D12_RESOURCE;
    mem.handle.win32.handle = memory_handle;
    mem.size = info.SizeInBytes; mem.flags = CUDA_EXTERNAL_MEMORY_DEDICATED;
    CUexternalMemory ext{}; CU(p_cuImportExternalMemory(&ext, &mem));
    CloseHandle(memory_handle); // CUDA does not take ownership of NT handles.
    CUDA_EXTERNAL_MEMORY_BUFFER_DESC map{}; map.size = total;
    CUdeviceptr base{}; CU(p_cuExternalMemoryGetMappedBuffer(&base, ext, &map));

    ComPtr<ID3D12Fence> fence;
    DX(device->CreateFence(0, D3D12_FENCE_FLAG_SHARED, IID_PPV_ARGS(&fence)));
    HANDLE fence_handle{};
    DX(device->CreateSharedHandle(fence.Get(), nullptr, GENERIC_ALL, nullptr, &fence_handle));
    CUDA_EXTERNAL_SEMAPHORE_HANDLE_DESC sem{};
    sem.type = CU_EXTERNAL_SEMAPHORE_HANDLE_TYPE_D3D12_FENCE; sem.handle.win32.handle = fence_handle;
    CUexternalSemaphore ext_sem{}; CU(p_cuImportExternalSemaphore(&ext_sem, &sem));
    CloseHandle(fence_handle);

    std::vector<std::uint32_t> expected(pages, 0);
    if (!std::strcmp(mode, "sparse")) { expected[0] = expected[pages/2] = expected[pages-1] = 1; }
    if (!std::strcmp(mode, "dense")) for (auto& flag : expected) flag = 1;
    D3D12_RANGE no_read{0,0}; void* data{};
    DX(upload->Map(0, &no_read, &data));
    auto* words = static_cast<std::uint32_t*>(data);
    const auto words_per_side = bytes / 4;
    for (UINT64 i = 0; i < words_per_side; ++i) {
        auto value = static_cast<std::uint32_t>(i * 2654435761u);
        words[i] = value; words[words_per_side + i] = value;
    }
    for (unsigned i = 0; i < pages; ++i) if (expected[i]) {
        // A changed word at the last position of a page checks the full loop.
        words[words_per_side + (i+1)*page/4 - 1] ^= 0x01020304;
    }
    // The GPU must overwrite every flag, including clean pages.
    std::memset(static_cast<char*>(data) + 2*bytes, 0xff, static_cast<size_t>(page));
    D3D12_RANGE wrote{0, static_cast<SIZE_T>(total)}; upload->Unmap(0, &wrote);

    ComPtr<ID3D12CommandQueue> queue; D3D12_COMMAND_QUEUE_DESC q{};
    q.Type = D3D12_COMMAND_LIST_TYPE_DIRECT;
    DX(device->CreateCommandQueue(&q, IID_PPV_ARGS(&queue)));
    ComPtr<ID3D12CommandAllocator> alloc;
    DX(device->CreateCommandAllocator(q.Type, IID_PPV_ARGS(&alloc)));
    ComPtr<ID3D12GraphicsCommandList> list;
    DX(device->CreateCommandList(0, q.Type, alloc.Get(), nullptr, IID_PPV_ARGS(&list)));
    transition(list.Get(), shared.Get(), D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST);
    list->CopyBufferRegion(shared.Get(), 0, upload.Get(), 0, total);
    transition(list.Get(), shared.Get(), D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON);
    DX(list->Close());
    ID3D12CommandList* first[] = {list.Get()};
    auto start = std::chrono::steady_clock::now();
    queue->ExecuteCommandLists(1, first); DX(queue->Signal(fence.Get(), 1));
    CUDA_EXTERNAL_SEMAPHORE_WAIT_PARAMS wp{}; wp.params.fence.value = 1;
    CU(p_cuWaitExternalSemaphoresAsync(&ext_sem, &wp, 1, stream));
    CUevent begin{}, end{}; CU(p_cuEventCreate(&begin, CU_EVENT_DEFAULT)); CU(p_cuEventCreate(&end, CU_EVENT_DEFAULT));
    CU(p_cuEventRecord(begin, stream));
    CUdeviceptr old_ptr = base, new_ptr = base + bytes, flag_ptr = base + 2*bytes;
    void* params[] = {&old_ptr, &new_ptr, &flag_ptr};
    CU(p_cuLaunchKernel(kernel, pages, 1, 1, 256, 1, 1, 0, stream, params, nullptr));
    CU(p_cuEventRecord(end, stream));
    CUDA_EXTERNAL_SEMAPHORE_SIGNAL_PARAMS sp{}; sp.params.fence.value = 2;
    CU(p_cuSignalExternalSemaphoresAsync(&ext_sem, &sp, 1, stream));
    DX(queue->Wait(fence.Get(), 2));

    // A separate allocator/list avoids resetting anything still in flight.
    ComPtr<ID3D12CommandAllocator> alloc2;
    DX(device->CreateCommandAllocator(q.Type, IID_PPV_ARGS(&alloc2)));
    ComPtr<ID3D12GraphicsCommandList> list2;
    DX(device->CreateCommandList(0, q.Type, alloc2.Get(), nullptr, IID_PPV_ARGS(&list2)));
    transition(list2.Get(), shared.Get(), D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_SOURCE);
    list2->CopyBufferRegion(readback.Get(), 0, shared.Get(), 2*bytes, flag_bytes);
    transition(list2.Get(), shared.Get(), D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON);
    DX(list2->Close());
    ID3D12CommandList* second[] = {list2.Get()};
    queue->ExecuteCommandLists(1, second); DX(queue->Signal(fence.Get(), 3));
    HANDLE finished = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    if (!finished) fail("completion event", GetLastError());
    DX(fence->SetEventOnCompletion(3, finished));
    if (WaitForSingleObject(finished, 30000) != WAIT_OBJECT_0) fail("GPU completion timeout", device->GetDeviceRemovedReason());
    if (fence->GetCompletedValue() == UINT64_MAX) fail("device removed", device->GetDeviceRemovedReason());
    CloseHandle(finished);
    CU(p_cuStreamSynchronize(stream));
    const double elapsed = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now()-start).count();
    float kernel_ms = 0; CU(p_cuEventElapsedTime(&kernel_ms, begin, end));
    D3D12_RANGE read_range{0, static_cast<SIZE_T>(flag_bytes)};
    DX(readback->Map(0, &read_range, &data));
    auto* got = static_cast<const std::uint32_t*>(data);
    unsigned dirty = 0;
    for (unsigned i = 0; i < pages; ++i) {
        if (got[i] != expected[i]) { std::fprintf(stderr,"page %u: got %u expected %u\n", i,got[i],expected[i]); fail("dirty-page mismatch", 0); }
        dirty += got[i];
    }
    readback->Unmap(0, &no_read);
    std::printf("PASS: %u pages, %u dirty; compared %llu bytes; readback %llu bytes\n",
        pages, dirty, static_cast<unsigned long long>(2*bytes), static_cast<unsigned long long>(flag_bytes));
    std::printf("CUDA kernel %.3f ms; full upload/compute/readback %.3f ms (cold, synthetic)\n", kernel_ms, elapsed);
    CU(p_cuEventDestroy(end)); CU(p_cuEventDestroy(begin));
    CU(p_cuMemFree(base)); CU(p_cuDestroyExternalMemory(ext)); CU(p_cuDestroyExternalSemaphore(ext_sem));
    CU(p_cuModuleUnload(module)); CU(p_cuStreamDestroy(stream));
    CU(p_cuCtxSetCurrent(nullptr)); CU(p_cuDevicePrimaryCtxRelease(cuda_device));
    FreeLibrary(driver);
    return 0;
}
