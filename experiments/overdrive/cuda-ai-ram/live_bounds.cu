#include <cuda_runtime.h>
#include <cstdint>
#include <cstring>
#include <mutex>
constexpr unsigned CAP=65552;
struct State {
    std::mutex lock;
    bool failed=false;
    int device=-1;
    uint32_t low=0; int32_t high=0;
    cudaStream_t stream=nullptr;
    unsigned char *host=nullptr,*a=nullptr,*b=nullptr;
    unsigned *out=nullptr,*hostout=nullptr;
};
// No teardown on the game path. State is process-lifetime, bounded, and
// never reused after a CUDA error (even if retirement cannot be established).
static State state;
__global__ void bounds(const unsigned char* a,const unsigned char* b,unsigned n,unsigned* out) {
    unsigned lo=n,hi=0;
    for(unsigned i=blockIdx.x*blockDim.x+threadIdx.x;i<n;i+=gridDim.x*blockDim.x) {
        if(a[i]!=b[i]) {lo=min(lo,i);hi=max(hi,i);}
    }
    if(lo<n){atomicMin(out,lo);atomicMax(out+1,hi);}
}
extern "C" __declspec(dllexport) int overdrive_compare_bounds(
    uint32_t low,int32_t high,const uint8_t* a,const uint8_t* b,uint32_t n,
    uint32_t* first,uint32_t* last) noexcept {
    try {
        std::lock_guard<std::mutex> guard(state.lock);
        if(state.failed||!a||!b||!first||!last||!n||n>CAP)return 0;
        auto fail=[](){state.failed=true;if(state.stream)cudaStreamSynchronize(state.stream);return 0;};
        if(state.device<0){
            int count=0;
            if(cudaGetDeviceCount(&count)!=cudaSuccess)return fail();
            char wanted[8];std::memcpy(wanted,&low,4);std::memcpy(wanted+4,&high,4);
            for(int i=0;i<count;++i){cudaDeviceProp p{};
                if(cudaGetDeviceProperties(&p,i)==cudaSuccess&&p.luidDeviceNodeMask==1&&!std::memcmp(wanted,p.luid,8)&&p.major==8&&p.minor==9){state.device=i;break;}}
            if(state.device<0)return fail();
            state.low=low;state.high=high;
            if(cudaSetDevice(state.device)!=cudaSuccess ||
               cudaStreamCreateWithFlags(&state.stream,cudaStreamNonBlocking)!=cudaSuccess ||
               cudaMallocHost((void**)&state.host,2*CAP)!=cudaSuccess ||
               cudaMallocHost((void**)&state.hostout,2*sizeof(unsigned))!=cudaSuccess ||
               cudaMalloc((void**)&state.a,CAP)!=cudaSuccess ||
               cudaMalloc((void**)&state.b,CAP)!=cudaSuccess ||
               cudaMalloc((void**)&state.out,2*sizeof(unsigned))!=cudaSuccess)return fail();
        }
        if(state.low!=low||state.high!=high)return 0;
        if(cudaSetDevice(state.device)!=cudaSuccess)return fail();
        std::memcpy(state.host,a,n);std::memcpy(state.host+CAP,b,n);
        state.hostout[0]=n;state.hostout[1]=0;
        if(cudaMemcpyAsync(state.a,state.host,n,cudaMemcpyHostToDevice,state.stream)!=cudaSuccess ||
           cudaMemcpyAsync(state.b,state.host+CAP,n,cudaMemcpyHostToDevice,state.stream)!=cudaSuccess ||
           cudaMemcpyAsync(state.out,state.hostout,2*sizeof(unsigned),cudaMemcpyHostToDevice,state.stream)!=cudaSuccess)return fail();
        bounds<<<32,256,0,state.stream>>>(state.a,state.b,n,state.out);
        if(cudaGetLastError()!=cudaSuccess ||
           cudaMemcpyAsync(state.hostout,state.out,2*sizeof(unsigned),cudaMemcpyDeviceToHost,state.stream)!=cudaSuccess ||
           cudaStreamSynchronize(state.stream)!=cudaSuccess)return fail();
        *first=state.hostout[0];*last=state.hostout[1];return 1;
    }catch(...){return 0;}
}

 // Batched exact comparison of live CPU-visible snapshots. No full mirrors;
 // one bounded pair of persistent staging buffers, one launch per batch.
 struct ScanInput { const uint8_t* now; const uint8_t* old; uint32_t len; };
 struct ScanRange { uint32_t off,len; };
 constexpr unsigned SCAN_CAP=(2u<<20)+4096, SCAN_COUNT=256;
 struct ScanState {
    std::mutex mutex; bool failed=false; int device=-1;
    uint32_t low=0; int32_t high=0; cudaStream_t stream=nullptr;
    uint8_t *host=nullptr,*now=nullptr,*old=nullptr;
    ScanRange *hr=nullptr,*dr=nullptr; uint32_t *hf=nullptr,*df=nullptr;
 };
 static ScanState scan;
 __global__ void scan_pages(const uint8_t* a,const uint8_t* b,const ScanRange* ranges,uint32_t* flags){
    auto r=ranges[blockIdx.x];unsigned changed=0;
    // Each range starts on a 16-byte boundary. Compare 128 bits per
    // load with a scalar tail; no overread of partial pieces.
    const auto* va=reinterpret_cast<const uint4*>(a+r.off);
    const auto* vb=reinterpret_cast<const uint4*>(b+r.off);
    unsigned words=r.len/16;
    for(unsigned i=threadIdx.x;i<words;i+=blockDim.x){
        uint4 x=va[i],y=vb[i];
        changed|=(x.x^y.x)|(x.y^y.y)|(x.z^y.z)|(x.w^y.w);
    }
    for(unsigned i=words*16+threadIdx.x;i<r.len;i+=blockDim.x)
        changed|=(a[r.off+i]!=b[r.off+i]);
    int any=__syncthreads_or(changed!=0);
    if(threadIdx.x==0)flags[blockIdx.x]=any!=0;
 }
 extern "C" __declspec(dllexport) int overdrive_scan_pages(uint32_t low,int32_t high,
     const ScanInput* input,uint32_t count,uint32_t* flags) noexcept {
    try {
      std::unique_lock<std::mutex> guard(scan.mutex,std::try_to_lock);
      if(!guard.owns_lock()||scan.failed||!input||!flags||!count||count>SCAN_COUNT)return 0;
      unsigned total=0;
      for(unsigned i=0;i<count;++i){
        unsigned padded=(input[i].len+15u)&~15u;
        if(!input[i].now||!input[i].old||!input[i].len||input[i].len>65536||padded>SCAN_CAP-total)return 0;
        total+=padded;
      }
      auto fail=[](){scan.failed=true;if(scan.stream)cudaStreamSynchronize(scan.stream);return 0;};
      if(scan.device<0){
        int n=0;if(cudaGetDeviceCount(&n)!=cudaSuccess)return fail();
        char wanted[8];std::memcpy(wanted,&low,4);std::memcpy(wanted+4,&high,4);
        for(int i=0;i<n;++i){cudaDeviceProp p{};
          if(cudaGetDeviceProperties(&p,i)==cudaSuccess&&p.luidDeviceNodeMask==1&&!std::memcmp(wanted,p.luid,8)&&p.major==8&&p.minor==9){scan.device=i;break;}}
        if(scan.device<0)return fail();
        scan.low=low;scan.high=high;
        if(cudaSetDevice(scan.device)!=cudaSuccess ||
           cudaStreamCreateWithFlags(&scan.stream,cudaStreamNonBlocking)!=cudaSuccess ||
           cudaMallocHost((void**)&scan.host,2*SCAN_CAP)!=cudaSuccess ||
           cudaMallocHost((void**)&scan.hr,SCAN_COUNT*sizeof(ScanRange))!=cudaSuccess ||
           cudaMallocHost((void**)&scan.hf,SCAN_COUNT*sizeof(uint32_t))!=cudaSuccess ||
           cudaMalloc((void**)&scan.now,SCAN_CAP)!=cudaSuccess ||
           cudaMalloc((void**)&scan.old,SCAN_CAP)!=cudaSuccess ||
           cudaMalloc((void**)&scan.dr,SCAN_COUNT*sizeof(ScanRange))!=cudaSuccess ||
           cudaMalloc((void**)&scan.df,SCAN_COUNT*sizeof(uint32_t))!=cudaSuccess)return fail();
      }
      if(scan.low!=low||scan.high!=high)return 0;
      if(cudaSetDevice(scan.device)!=cudaSuccess)return fail();
      unsigned at=0;
      for(unsigned i=0;i<count;++i){auto r=input[i];scan.hr[i]={at,r.len};
        std::memcpy(scan.host+at,r.now,r.len);std::memcpy(scan.host+SCAN_CAP+at,r.old,r.len);at+=(r.len+15u)&~15u;}
      if(cudaMemcpyAsync(scan.now,scan.host,total,cudaMemcpyHostToDevice,scan.stream)!=cudaSuccess ||
         cudaMemcpyAsync(scan.old,scan.host+SCAN_CAP,total,cudaMemcpyHostToDevice,scan.stream)!=cudaSuccess ||
         cudaMemcpyAsync(scan.dr,scan.hr,count*sizeof(ScanRange),cudaMemcpyHostToDevice,scan.stream)!=cudaSuccess)return fail();
      scan_pages<<<count,256,0,scan.stream>>>(scan.now,scan.old,scan.dr,scan.df);
      if(cudaGetLastError()!=cudaSuccess ||
         cudaMemcpyAsync(scan.hf,scan.df,count*sizeof(uint32_t),cudaMemcpyDeviceToHost,scan.stream)!=cudaSuccess ||
         cudaStreamSynchronize(scan.stream)!=cudaSuccess)return fail();
      std::memcpy(flags,scan.hf,count*sizeof(uint32_t));return 1;
    }catch(...){return 0;}
 }
