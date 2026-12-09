// SPDX-License-Identifier: GPL-3.0-or-later
// Experimental live D3D12/CUDA shared committed buffers. No title bytes
// are copied into CUDA-owned allocations. D3D12 and CUDA use the same VRAM.
// The prehash is idempotent: a safely drained failure may be redone by D3D12.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <d3d12.h>
#include <wrl/client.h>
#include <cuda_runtime.h>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <new>
#include <atomic>
#include <cstdio>
#include <thread>
#include <chrono>
using Microsoft::WRL::ComPtr;
namespace {
struct Interop {
    std::mutex mutex;
    int device=-1;
    bool disabled=false;
    ComPtr<ID3D12Device> d3d;
    ComPtr<ID3D12CommandQueue> queue;
    ComPtr<ID3D12Fence> fence;
    cudaExternalSemaphore_t semaphore=nullptr;
    cudaStream_t stream=nullptr;
    uint64_t value=0;
    std::atomic<uint64_t> enqueued{0};
};
// Process lifetime. Destructors must not run under the Windows loader lock.
Interop& state(){static auto* s=new Interop;return *s;}
struct Mapping {
    ComPtr<ID3D12Resource> resource;
    cudaExternalMemory_t mem=nullptr;
    void* ptr=nullptr;
    uint64_t bytes=0;
    int device=-1;
};
bool init(Interop& s,ID3D12Device* d) {
    if(s.disabled)return false;
    if(s.device>=0)return s.d3d.Get()==d && cudaSetDevice(s.device)==cudaSuccess;
    const LUID luid=d->GetAdapterLuid();
    int count=0;
    if(cudaGetDeviceCount(&count)!=cudaSuccess)return false;
    int selected=-1;
    for(int i=0;i<count;++i){cudaDeviceProp p{};
        if(cudaGetDeviceProperties(&p,i)==cudaSuccess && p.luidDeviceNodeMask==1 &&
           !std::memcmp(p.luid,&luid,sizeof(luid)) && p.major==8 && p.minor==9){selected=i;break;}}
    if(selected<0)return false;
    s.disabled=true; // any partial initialization is never reused
    if(cudaSetDevice(selected)!=cudaSuccess ||
       FAILED(d->CreateFence(0,D3D12_FENCE_FLAG_SHARED,IID_PPV_ARGS(&s.fence))))return false;
    HANDLE h=nullptr;
    if(FAILED(d->CreateSharedHandle(s.fence.Get(),nullptr,GENERIC_ALL,nullptr,&h)))return false;
    cudaExternalSemaphoreHandleDesc desc{};
    desc.type=cudaExternalSemaphoreHandleTypeD3D12Fence;desc.handle.win32.handle=h;
    const auto imported=cudaImportExternalSemaphore(&s.semaphore,&desc);
    CloseHandle(h);
    if(imported!=cudaSuccess || cudaStreamCreateWithFlags(&s.stream,cudaStreamNonBlocking)!=cudaSuccess)return false;
    s.d3d=d;s.device=selected;s.disabled=false;
    // Monitor a fence handoff without blocking the submission thread.
    // A lost CUDA signal must never allow D3D12 to consume incomplete hashes.
    // On prolonged no-progress or device loss fail closed instead of hanging
    // indefinitely behind an external fence. Active only with this opt-in path.
    try{
        std::thread([&s]{
            uint64_t last=0;auto since=std::chrono::steady_clock::now();
            for(;;){
                std::this_thread::sleep_for(std::chrono::milliseconds(250));
                const uint64_t want=s.enqueued.load(std::memory_order_acquire);
                const uint64_t done=s.fence->GetCompletedValue();
                if(done!=last || !want || done>=want){last=done;since=std::chrono::steady_clock::now();continue;}
                if(std::chrono::steady_clock::now()-since>std::chrono::seconds(45)){
                    std::fputs("overdrive: CUDA shared fence made no progress; stopping rather than consuming invalid hashes\n",stderr);
                    TerminateProcess(GetCurrentProcess(),1);
                }
            }
        }).detach();
    }catch(...){s.disabled=true;return false;}
    return true;
}
struct Run {const Mapping* data;const Mapping* hash;uint32_t first,skew,size,pieces;};
struct DeviceRun {const uint4* data;uint4* hash;uint32_t first,skew,size,pieces,group_end;};
constexpr unsigned MAX_RUNS=32;
struct Batch {DeviceRun runs[MAX_RUNS];uint32_t count;};
__device__ __forceinline__ uint4 rot1(uint4 a){return make_uint4(a.y,a.z,a.w,a.x);}
__device__ __forceinline__ uint4 rot2(uint4 a){return make_uint4(a.z,a.w,a.x,a.y);}
__device__ __forceinline__ uint4 add(uint4 a,uint4 b){return make_uint4(a.x+b.x,a.y+b.y,a.z+b.z,a.w+b.w);}
__device__ __forceinline__ uint4 xorv(uint4 a,uint4 b){return make_uint4(a.x^b.x,a.y^b.y,a.z^b.z,a.w^b.w);}
__device__ __forceinline__ uint4 shr(uint4 a,unsigned n){return make_uint4(a.x>>n,a.y>>n,a.z>>n,a.w>>n);}
__device__ __forceinline__ uint4 mul(uint4 a,uint4 b){return make_uint4(a.x*b.x,a.y*b.y,a.z*b.z,a.w*b.w);}
__device__ __forceinline__ uint4 splat(uint32_t v){return make_uint4(v,v,v,v);}
// Bit-for-bit port of CARD_COMPARE_WIDE's compare==0 mode. Exactly 64
// logical lanes and the same wraparound arithmetic and 16-byte bounds.
__global__ void prehash(Batch batch) {
    unsigned r=0;
    while(r+1<batch.count && blockIdx.x>=batch.runs[r].group_end)++r;
    const DeviceRun q=batch.runs[r];
    const uint32_t group=blockIdx.x-(r?batch.runs[r-1].group_end:0);
    const uint32_t piece=q.first+group,t=threadIdx.x;
    uint32_t lo=piece*65536u;
    lo=lo>q.skew?lo-q.skew:0;
    uint32_t hi=min((piece+1u)*65536u-q.skew,q.size);
    lo&=~15u;hi=(hi+15u)&~15u;
    uint4 h=xorv(make_uint4(0x9E3779B9u,0x85EBCA6Bu,0xC2B2AE35u,0x27D4EB2Fu),splat((t+1u)*0x9E3779B1u));
    for(uint32_t at=lo+t*16u;at<hi;at+=1024u){
        h=mul(xorv(h,q.data[at/16]),make_uint4(0x01000193u,0x9E3779B1u,0x85EBCA77u,0xC2B2AE3Du));
        h=xorv(rot1(h),shr(h,15));
    }
    h=mul(xorv(h,shr(h,16)),splat(0x85EBCA6Bu));h=add(h,rot1(h));
    h=mul(xorv(h,shr(h,13)),splat(0xC2B2AE35u));h=add(h,rot2(h));h=xorv(h,shr(h,16));
    // Two warp reductions replace 64 serial shared-memory reads by lane 0.
    // Modular u32 addition is associative, so hashes remain bit-exact.
    for(unsigned offset=16;offset;offset>>=1){
        h.x+=__shfl_down_sync(0xffffffffu,h.x,offset);
        h.y+=__shfl_down_sync(0xffffffffu,h.y,offset);
        h.z+=__shfl_down_sync(0xffffffffu,h.z,offset);
        h.w+=__shfl_down_sync(0xffffffffu,h.w,offset);
    }
    __shared__ uint4 sums[2];
    if((t&31u)==0)sums[t>>5]=h;
    __syncthreads();
    if(t==0)q.hash[piece]=add(sums[0],sums[1]);
}
bool valid(const Run& r){
    if(!r.data||!r.hash||!r.data->ptr||!r.hash->ptr||!r.pieces||
       !r.size||(r.size&15u)||r.size>r.data->bytes||r.skew>=65536u)return false;
    const uint64_t end=uint64_t(r.first)+r.pieces;
    return end<=65535u && end*16<=r.hash->bytes &&
        uint64_t(r.first)*65536u<uint64_t(r.size)+r.skew &&
        (end-1)*65536u<uint64_t(r.size)+r.skew;
}
} // namespace
extern "C" __declspec(dllexport) void* overdrive_vram_import(void* device,void* resource) noexcept {
    try{
        auto& s=state();std::lock_guard<std::mutex> lock(s.mutex);
        auto* d=static_cast<ID3D12Device*>(device);auto* b=static_cast<ID3D12Resource*>(resource);
        if(!d||!b||!init(s,d))return nullptr;
        const auto desc=b->GetDesc();
        D3D12_HEAP_PROPERTIES props{};D3D12_HEAP_FLAGS flags{};
        if(desc.Dimension!=D3D12_RESOURCE_DIMENSION_BUFFER ||
           FAILED(b->GetHeapProperties(&props,&flags)) || props.Type!=D3D12_HEAP_TYPE_DEFAULT ||
           !(flags&D3D12_HEAP_FLAG_SHARED))return nullptr;
        const auto info=d->GetResourceAllocationInfo(0,1,&desc);
        if(info.SizeInBytes==UINT64_MAX||info.SizeInBytes<desc.Width)return nullptr;
        auto* m=new(std::nothrow) Mapping;if(!m)return nullptr;
        HANDLE h=nullptr;
        if(FAILED(d->CreateSharedHandle(b,nullptr,GENERIC_ALL,nullptr,&h))){delete m;return nullptr;}
        cudaExternalMemoryHandleDesc import{};
        import.type=cudaExternalMemoryHandleTypeD3D12Resource;
        import.handle.win32.handle=h;import.size=info.SizeInBytes;import.flags=cudaExternalMemoryDedicated;
        const auto result=cudaImportExternalMemory(&m->mem,&import);CloseHandle(h);
        if(result!=cudaSuccess){delete m;return nullptr;}
        cudaExternalMemoryBufferDesc map{};map.size=desc.Width;
        if(cudaExternalMemoryGetMappedBuffer(&m->ptr,m->mem,&map)!=cudaSuccess){
            cudaDestroyExternalMemory(m->mem);delete m;return nullptr;
        }
        m->resource=b;m->bytes=desc.Width;m->device=s.device;return m;
    }catch(...){return nullptr;}
}
// Called only when the last flight holding the Shadow has retired.
extern "C" __declspec(dllexport) void overdrive_vram_release(void* mapping) noexcept {
    try{
        auto* m=static_cast<Mapping*>(mapping);if(!m)return;
        auto& s=state();std::lock_guard<std::mutex> lock(s.mutex);
        if(cudaSetDevice(m->device)!=cudaSuccess || cudaFree(m->ptr)!=cudaSuccess ||
           cudaDestroyExternalMemory(m->mem)!=cudaSuccess){
            s.disabled=true;return; // retain ownership on an uncertain CUDA error
        }
        delete m;
    }catch(...){}
}
// 1: handoff queued (D3D12 waits on CUDA, not the CPU).
// 0: stock idempotent prehash may run, no outstanding CUDA access.
// -1: cannot establish retirement; caller must fail closed.
extern "C" __declspec(dllexport) int overdrive_vram_hash(void* queue,const Run* runs,uint32_t count) noexcept {
    try{
        auto& s=state();std::lock_guard<std::mutex> lock(s.mutex);
        auto* q=static_cast<ID3D12CommandQueue*>(queue);
        if(s.disabled||s.device<0||!q||!runs||!count||count>4096||
           (s.queue&&s.queue.Get()!=q)||cudaSetDevice(s.device)!=cudaSuccess)return 0;
        for(unsigned i=0;i<count;++i)if(!valid(runs[i]))return 0;
        if(s.value>UINT64_MAX-2)return 0;
        s.queue=q;
        const uint64_t incoming=++s.value,outgoing=++s.value;
        if(FAILED(q->Signal(s.fence.Get(),incoming)))return -1;
        cudaExternalSemaphoreWaitParams wait{};wait.params.fence.value=incoming;
        auto drained=[&](){s.disabled=true;return cudaStreamSynchronize(s.stream)==cudaSuccess?0:-1;};
        if(cudaWaitExternalSemaphoresAsync(&s.semaphore,&wait,1,s.stream)!=cudaSuccess)return drained();
        // Kernel arguments are captured by the runtime at launch; no shared
        // host descriptor ring or per-submit allocation. Overlapping hash
        // ranges are handled by the Rust caller (deduplicated before batching).
        for(unsigned at=0;at<count;){
            Batch b{};uint32_t groups=0;
            while(at<count&&b.count<MAX_RUNS){
                const Run& r=runs[at++];groups+=r.pieces;
                b.runs[b.count++]={static_cast<const uint4*>(r.data->ptr),static_cast<uint4*>(r.hash->ptr),
                    r.first,r.skew,r.size,r.pieces,groups};
            }
            prehash<<<groups,64,0,s.stream>>>(b);
            if(cudaGetLastError()!=cudaSuccess)return drained();
        }
        cudaExternalSemaphoreSignalParams signal{};signal.params.fence.value=outgoing;
        if(cudaSignalExternalSemaphoresAsync(&s.semaphore,&signal,1,s.stream)!=cudaSuccess)return drained();
        s.enqueued.store(outgoing,std::memory_order_release);
        if(FAILED(q->Wait(s.fence.Get(),outgoing)))return -1;
        return 1;
    }catch(...){return -1;}
}
