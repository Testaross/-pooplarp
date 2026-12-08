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
