//! D3D12 swap chain + `larp_imgui::Ui` panel renderer and GPU adapter detection for LARP-RR.

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::{Interface, Result};

const BUFFERS: u32 = 2;
pub const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

pub struct Gpu {
    ui: larp_imgui::Ui,
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    swap: IDXGISwapChain3,
    rtv: ID3D12DescriptorHeap,
    rtv_step: usize,
    buffers: Vec<ID3D12Resource>,
    alloc: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    fence: ID3D12Fence,
    fence_value: u64,
    event: HANDLE,
    pub width: u32,
    pub height: u32,
    pub adapter_label: String,
}

fn transition(
    resource: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: borrowed pointer; barrier does not take ownership.
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

fn detect_adapter(factory: &IDXGIFactory4, device: &ID3D12Device) -> String {
    unsafe {
        let luid = device.GetAdapterLuid();
        if let Ok(adapter) = factory.EnumAdapterByLuid::<IDXGIAdapter1>(luid)
            && let Ok(desc) = adapter.GetDesc1()
        {
            let end = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..end]).trim().to_owned();
            let vram_gb = (desc.DedicatedVideoMemory as f64) / (1024.0 * 1024.0 * 1024.0);
            if !name.is_empty() {
                return format!("{name} ({:.0} GB VRAM)", vram_gb.round());
            }
        }
    }
    "Direct3D 12 GPU".to_owned()
}

impl Gpu {
    pub fn new(hwnd: HWND, width: u32, height: u32) -> Result<Self> {
        unsafe {
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut device)?;
            let device = device.ok_or_else(windows::core::Error::empty)?;
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })?;
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let adapter_label = detect_adapter(&factory, &device);
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width.max(1),
                Height: height.max(1),
                Format: FORMAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: BUFFERS,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_UNSPECIFIED,
                ..Default::default()
            };
            let swap: IDXGISwapChain1 = factory.CreateSwapChainForHwnd(&queue, hwnd, &desc, None, None)?;
            let _ = factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);
            let swap: IDXGISwapChain3 = swap.cast()?;
            let rtv: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: BUFFERS,
                ..Default::default()
            })?;
            let rtv_step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize;
            let alloc: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &alloc, None)?;
            list.Close()?;
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            let event = CreateEventW(None, false, false, None)?;
            // SAFETY: `ui` is declared first so it drops before `device`.
            let ui = larp_imgui::Ui::new(device.as_raw(), BUFFERS).ok_or_else(windows::core::Error::empty)?;
            let mut gpu = Self {
                ui,
                device,
                queue,
                swap,
                rtv,
                rtv_step,
                buffers: Vec::new(),
                alloc,
                list,
                fence,
                fence_value: 0,
                event,
                width: width.max(1),
                height: height.max(1),
                adapter_label,
            };
            gpu.views()?;
            Ok(gpu)
        }
    }

    fn views(&mut self) -> Result<()> {
        self.buffers.clear();
        unsafe {
            let start = self.rtv.GetCPUDescriptorHandleForHeapStart();
            for i in 0..BUFFERS {
                let b: ID3D12Resource = self.swap.GetBuffer(i)?;
                let h = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start.ptr + i as usize * self.rtv_step };
                self.device.CreateRenderTargetView(&b, None, h);
                self.buffers.push(b);
            }
        }
        Ok(())
    }

    fn wait(&mut self) -> Result<()> {
        self.fence_value += 1;
        unsafe {
            self.queue.Signal(&self.fence, self.fence_value)?;
            if self.fence.GetCompletedValue() < self.fence_value {
                self.fence.SetEventOnCompletion(self.fence_value, self.event)?;
                WaitForSingleObject(self.event, INFINITE);
            }
        }
        Ok(())
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height) == (self.width, self.height) {
            return Ok(());
        }
        self.wait()?;
        self.buffers.clear();
        unsafe { self.swap.ResizeBuffers(0, width, height, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))? };
        self.width = width;
        self.height = height;
        self.views()
    }

    pub fn draw_panel(
        &mut self,
        panel: &larp_imgui::PanelView,
        scale: f32,
        now: f64,
        backdrop: [f32; 4],
    ) -> Result<()> {
        self.ui.frame_keyed(None, None, Some(panel), self.width, self.height, scale, now, FORMAT.0 as u32);
        unsafe {
            let i = self.swap.GetCurrentBackBufferIndex() as usize;
            let back = self.buffers[i].clone();
            let h = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: self.rtv.GetCPUDescriptorHandleForHeapStart().ptr + i * self.rtv_step,
            };
            self.alloc.Reset()?;
            self.list.Reset(&self.alloc, None)?;
            self.list.ResourceBarrier(&[transition(
                &back,
                D3D12_RESOURCE_STATE_PRESENT,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            )]);
            self.list.ClearRenderTargetView(h, &backdrop, None);
            // SAFETY: command list is open and `back` is in RENDER_TARGET state.
            self.ui.record(self.list.as_raw(), back.as_raw());
            self.list.ResourceBarrier(&[transition(
                &back,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                D3D12_RESOURCE_STATE_PRESENT,
            )]);
            self.list.Close()?;
            self.queue.ExecuteCommandLists(&[Some(self.list.cast()?)]);
            self.swap.Present(1, DXGI_PRESENT(0)).ok()?;
        }
        self.wait()
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        let _ = self.wait();
        unsafe {
            let _ = CloseHandle(self.event);
        }
    }
}
