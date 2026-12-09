//! Opt-in, shared-VRAM CUDA prehash. The stock D3D12 posthash/fetch stays
//! authoritative. A Shadow owns its imports for the lifetime of its flights.
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::sync::OnceLock;
use windows::core::{Interface, PCSTR, PCWSTR};
use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Resource, ID3D12CommandQueue};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW,
    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32};
type Import = unsafe extern "C" fn(*mut c_void,*mut c_void)->*mut c_void;
type Release = unsafe extern "C" fn(*mut c_void);
type Submit = unsafe extern "C" fn(*mut c_void,*const Run,u32)->i32;
struct Api { import: Import, release: Release, submit: Submit }
static API: OnceLock<Option<Api>>=OnceLock::new();
pub(crate) fn enabled()->bool{
    static ON: OnceLock<bool>=OnceLock::new();
    *ON.get_or_init(|| !crate::host::on_wine() && std::env::var_os("LARP_OVERDRIVE_CUDA_VRAM").is_some_and(|v|v=="1"))
}
fn api()->Option<&'static Api>{
    API.get_or_init(||{
        if !enabled(){return None}
        let path=std::env::current_exe().ok()?.with_file_name("overdrive_live_cuda.dll");
        let wide:Vec<u16>=path.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: absolute DLL path; module stays loaded for the process.
        unsafe{
            let dll=LoadLibraryExW(PCWSTR::from_raw(wide.as_ptr()),None,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR|LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let import=GetProcAddress(dll,PCSTR::from_raw(c"overdrive_vram_import".as_ptr().cast()))?;
            let release=GetProcAddress(dll,PCSTR::from_raw(c"overdrive_vram_release".as_ptr().cast()))?;
            let submit=GetProcAddress(dll,PCSTR::from_raw(c"overdrive_vram_hash".as_ptr().cast()))?;
            Some(Api{
                import:std::mem::transmute::<unsafe extern "system" fn()->isize,Import>(import),
                release:std::mem::transmute::<unsafe extern "system" fn()->isize,Release>(release),
                submit:std::mem::transmute::<unsafe extern "system" fn()->isize,Submit>(submit),
            })
        }
    }).as_ref()
}
pub(crate) fn available()->bool{api().is_some()}
pub(crate) struct Mapping{ token:usize,release:Release }
impl Mapping {
    pub(crate) fn new(device:&ID3D12Device,resource:&ID3D12Resource)->Option<Self>{
        let a=api()?;
        // SAFETY: the live COM pointers are retained by a successful import.
        let p=unsafe{(a.import)(device.as_raw(),resource.as_raw())};
        (!p.is_null()).then_some(Self{token:p as usize,release:a.release})
    }
}
impl Drop for Mapping{
    fn drop(&mut self){
        if self.token!=0{
            // SAFETY: the Shadow remains held by every flight that names it,
            // until its D3D12 fence (after the CUDA wait) completes.
            unsafe{(self.release)(self.token as *mut c_void)}
        }
    }
}
#[repr(C)]
pub(crate) struct Run {
    data:usize,hash:usize,first:u32,skew:u32,size:u32,pieces:u32,
}
impl Run {
    pub(crate) fn new(data:&Mapping,hash:&Mapping,span:&crate::shadow::CardSpan,size:u64)->Option<Self>{
        Some(Self{data:data.token,hash:hash.token,first:span.first,skew:span.skew,
            size:u32::try_from(size).ok()?,pieces:span.pieces})
    }
}
/// SAFETY: every Run's owner stays alive through the queue's later
/// retirement, and the supplied queue is ordered after its D3D12 writes.
/// On return 1, that same queue has a wait for the CUDA hash updates.
pub(crate) unsafe fn submit(queue:&ID3D12CommandQueue,runs:&[Run])->i32{
    if runs.is_empty()||runs.len()>4096{return 0}
    let Some(a)=api() else{return 0};
    unsafe{(a.submit)(queue.as_raw(),runs.as_ptr(),runs.len() as u32)}
}
