// SPDX-License-Identifier: GPL-3.0-or-later
// Hardware gate for the actual DLL's D3D12/CUDA shared VRAM prehash API.
// Deliberately standalone: never test correctness for the first time on a save.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include <wrl/client.h>
#include <cuda_runtime.h>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <array>
#include <algorithm>
#include <vector>
using Microsoft::WRL::ComPtr;
extern "C" void* overdrive_vram_import(void*,void*) noexcept;
extern "C" void overdrive_vram_release(void*) noexcept;
struct Run{const void* data;const void* hash;uint32_t first,skew,size,pieces;};
extern "C" int overdrive_vram_hash(void*,const Run*,uint32_t) noexcept;
[[noreturn]] void bad(const char* msg){std::fprintf(stderr,"%s\n",msg);std::exit(1);}
#define DX(x) do{if(FAILED(x))bad(#x);}while(0)
#define CU(x) do{if((x)!=cudaSuccess)bad(#x);}while(0)
using Hash=std::array<uint32_t,4>;
Hash cpu_hash(const std::vector<uint8_t>& data,uint32_t piece,uint32_t skew){
    uint32_t lo=piece*65536u;lo=lo>skew?lo-skew:0;lo&=~15u;
    uint32_t hi=std::min((piece+1u)*65536u-skew,uint32_t(data.size()));hi=(hi+15u)&~15u;
    Hash sum{};
    for(uint32_t t=0;t<64;++t){
        Hash h{0x9E3779B9u,0x85EBCA6Bu,0xC2B2AE35u,0x27D4EB2Fu};
        for(auto& v:h)v^=(t+1u)*0x9E3779B1u;
        const Hash m{0x01000193u,0x9E3779B1u,0x85EBCA77u,0xC2B2AE3Du};
        for(uint32_t at=lo+t*16;at<hi;at+=1024){
            Hash v{};std::memcpy(v.data(),data.data()+at,16);
            for(unsigned i=0;i<4;++i)h[i]=(h[i]^v[i])*m[i];
            auto old=h;for(unsigned i=0;i<4;++i)h[i]=old[(i+1)%4]^(old[i]>>15);
        }
        for(auto& v:h)v=(v^(v>>16))*0x85EBCA6Bu;
        auto old=h;for(unsigned i=0;i<4;++i)h[i]+=old[(i+1)%4];
        for(auto& v:h)v=(v^(v>>13))*0xC2B2AE35u;
        old=h;for(unsigned i=0;i<4;++i)h[i]+=old[(i+2)%4];
        for(unsigned i=0;i<4;++i){h[i]^=h[i]>>16;sum[i]+=h[i];}
    }
    return sum;
}
ComPtr<ID3D12Resource> buffer(ID3D12Device* d,uint64_t n,D3D12_HEAP_TYPE type,bool share){
    D3D12_HEAP_PROPERTIES h{};h.Type=type;h.CreationNodeMask=h.VisibleNodeMask=1;
    D3D12_RESOURCE_DESC r{};r.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER;r.Width=n;r.Height=1;
    r.DepthOrArraySize=r.MipLevels=1;r.SampleDesc.Count=1;r.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    r.Flags=type==D3D12_HEAP_TYPE_DEFAULT?D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS:D3D12_RESOURCE_FLAG_NONE;
    auto st=type==D3D12_HEAP_TYPE_UPLOAD?D3D12_RESOURCE_STATE_GENERIC_READ:
        type==D3D12_HEAP_TYPE_READBACK?D3D12_RESOURCE_STATE_COPY_DEST:D3D12_RESOURCE_STATE_COMMON;
    ComPtr<ID3D12Resource> out;
    DX(d->CreateCommittedResource(&h,share?D3D12_HEAP_FLAG_SHARED:D3D12_HEAP_FLAG_NONE,&r,st,nullptr,IID_PPV_ARGS(&out)));
    return out;
}
void trans(ID3D12GraphicsCommandList* l,ID3D12Resource* r,D3D12_RESOURCE_STATES a,D3D12_RESOURCE_STATES b){
    D3D12_RESOURCE_BARRIER x{};x.Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
    x.Transition.pResource=r;x.Transition.Subresource=D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
    x.Transition.StateBefore=a;x.Transition.StateAfter=b;l->ResourceBarrier(1,&x);
}
int main(){
    int n=0;CU(cudaGetDeviceCount(&n));
    ComPtr<IDXGIFactory4> factory;DX(CreateDXGIFactory1(IID_PPV_ARGS(&factory)));
    ComPtr<ID3D12Device> d;
    for(int i=0;i<n&&!d;++i){cudaDeviceProp p{};CU(cudaGetDeviceProperties(&p,i));
        if(p.major!=8||p.minor!=9||p.luidDeviceNodeMask!=1)continue;
        LUID id{};std::memcpy(&id,p.luid,8);ComPtr<IDXGIAdapter1> adapter;
        if(SUCCEEDED(factory->EnumAdapterByLuid(id,IID_PPV_ARGS(&adapter))))
            D3D12CreateDevice(adapter.Get(),D3D_FEATURE_LEVEL_12_0,IID_PPV_ARGS(&d));
    }
    if(!d)bad("No matched Ada D3D12 adapter");
    constexpr uint32_t size=16*1024*1024+32,pages=size/65536+2;
    auto data=buffer(d.Get(),size,D3D12_HEAP_TYPE_DEFAULT,true);
    auto hashes=buffer(d.Get(),pages*16,D3D12_HEAP_TYPE_DEFAULT,true);
    auto up=buffer(d.Get(),size,D3D12_HEAP_TYPE_UPLOAD,false);
    auto read=buffer(d.Get(),pages*16,D3D12_HEAP_TYPE_READBACK,false);
    auto m=overdrive_vram_import(d.Get(),data.Get()),h=overdrive_vram_import(d.Get(),hashes.Get());
    if(!m||!h)bad("Shared VRAM import failed");
    D3D12_COMMAND_QUEUE_DESC qd{};qd.Type=D3D12_COMMAND_LIST_TYPE_DIRECT;
    ComPtr<ID3D12CommandQueue> q;DX(d->CreateCommandQueue(&qd,IID_PPV_ARGS(&q)));
    ComPtr<ID3D12CommandAllocator> a,b;
    DX(d->CreateCommandAllocator(qd.Type,IID_PPV_ARGS(&a)));DX(d->CreateCommandAllocator(qd.Type,IID_PPV_ARGS(&b)));
    ComPtr<ID3D12GraphicsCommandList> before,after;
    DX(d->CreateCommandList(0,qd.Type,a.Get(),nullptr,IID_PPV_ARGS(&before)));DX(before->Close());
    DX(d->CreateCommandList(0,qd.Type,b.Get(),nullptr,IID_PPV_ARGS(&after)));DX(after->Close());
    ComPtr<ID3D12Fence> fence;DX(d->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&fence)));
    HANDLE event=CreateEventW(nullptr,FALSE,FALSE,nullptr);if(!event)bad("event");
    std::vector<uint8_t> source(size);
    for(unsigned iter=0;iter<8;++iter){
        uint32_t skew=iter%2?65519:0;
        uint32_t used=(size+skew+65535)/65536;
        uint32_t rng=0x2dc42a41u+iter;
        for(auto& v:source){rng^=rng<<13;rng^=rng>>17;rng^=rng<<5;v=iter<2?0:uint8_t(rng);}
        if(iter==2)source.back()^=0xff;
        void* p=nullptr;D3D12_RANGE none{0,0};DX(up->Map(0,&none,&p));
        std::memcpy(p,source.data(),size);D3D12_RANGE wrote{0,size};up->Unmap(0,&wrote);
        DX(a->Reset());DX(before->Reset(a.Get(),nullptr));
        trans(before.Get(),data.Get(),D3D12_RESOURCE_STATE_COMMON,D3D12_RESOURCE_STATE_COPY_DEST);
        before->CopyBufferRegion(data.Get(),0,up.Get(),0,size);
        trans(before.Get(),data.Get(),D3D12_RESOURCE_STATE_COPY_DEST,D3D12_RESOURCE_STATE_COMMON);
        DX(before->Close());ID3D12CommandList* l1[]={before.Get()};q->ExecuteCommandLists(1,l1);
        std::vector<Run> runs;
        // >32 disjoint ranges exercises the multi-kernel batch handoff.
        for(uint32_t first=0;first<used;){uint32_t count=std::min(used-first,iter%2?3u:used);
            runs.push_back({m,h,first,skew,size,count});first+=count;}
        if(overdrive_vram_hash(q.Get(),runs.data(),uint32_t(runs.size()))!=1)bad("Live CUDA prehash did not queue");
        DX(b->Reset());DX(after->Reset(b.Get(),nullptr));
        trans(after.Get(),hashes.Get(),D3D12_RESOURCE_STATE_COMMON,D3D12_RESOURCE_STATE_COPY_SOURCE);
        after->CopyBufferRegion(read.Get(),0,hashes.Get(),0,used*16);
        trans(after.Get(),hashes.Get(),D3D12_RESOURCE_STATE_COPY_SOURCE,D3D12_RESOURCE_STATE_COMMON);
        DX(after->Close());ID3D12CommandList* l2[]={after.Get()};q->ExecuteCommandLists(1,l2);
        DX(q->Signal(fence.Get(),iter+1));DX(fence->SetEventOnCompletion(iter+1,event));
        if(WaitForSingleObject(event,45000)!=WAIT_OBJECT_0||fence->GetCompletedValue()==UINT64_MAX)bad("Fence handoff failed");
        D3D12_RANGE range{0,used*16};DX(read->Map(0,&range,&p));
        const auto* got=static_cast<const uint8_t*>(p);
        for(uint32_t i=0;i<used;++i){const Hash expected=cpu_hash(source,i,skew);
            if(std::memcmp(got+i*16,expected.data(),16)!=0){std::fprintf(stderr,"iter=%u piece=%u skew=%u\n",iter,i,skew);bad("hash mismatch");}}
        read->Unmap(0,&none);std::printf("Shared VRAM parity pass %u: %u pieces, skew %u, %zu ranges\n",iter,used,skew,runs.size());
    }
    overdrive_vram_release(h);overdrive_vram_release(m);CloseHandle(event);
    std::puts("Shared D3D12/CUDA VRAM hardware parity PASS");return 0;
}
