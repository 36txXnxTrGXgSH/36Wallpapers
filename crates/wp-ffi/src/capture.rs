//! Capture d'écran et de fenêtre par Windows Graphics Capture (WGC).
//!
//! WGC est l'API officielle de Windows 10/11 (celle de l'outil Capture d'écran) :
//! fonctionne avec les jeux en plein écran fenêtré, capture une fenêtre même partiellement
//! recouverte, et livre des **textures GPU** — aucune copie vers la RAM. La bordure jaune
//! de capture est désactivée quand Windows le permet (Windows 11).

use std::sync::{Arc, Mutex, PoisonError};

use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, Interface};

use crate::util::{hwnd_to_isize, isize_to_hwnd};
use crate::{FfiError, Result};

fn win32(context: &'static str) -> impl FnOnce(windows::core::Error) -> FfiError {
    move |source| FfiError::Win32 { context, source }
}

/// Périphérique Direct3D 11 partagé par la capture et l'encodeur matériel.
///
/// Protégé pour un usage multithread (`SetMultithreadProtected`) : les images arrivent
/// sur un thread du pool Windows tandis que l'encodeur travaille sur le sien.
#[derive(Debug, Clone)]
pub struct D3dDevice {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    winrt: IDirect3DDevice,
}

impl D3dDevice {
    /// Crée un périphérique matériel compatible BGRA (capture) et vidéo (encodage).
    pub fn new() -> Result<Self> {
        let mut device = None;
        let mut context = None;
        // SAFETY: pointeurs de sortie valides ; adaptateur par défaut, sans logiciel.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )
        }
        .map_err(win32("D3D11CreateDevice"))?;
        let (Some(device), Some(context)) = (device, context) else {
            return Err(FfiError::DesktopNotFound("périphérique D3D11"));
        };
        let multithread: ID3D11Multithread = device.cast().map_err(win32("ID3D11Multithread"))?;
        // SAFETY: interface valide ; active le verrou interne du contexte immédiat.
        let _ = unsafe { multithread.SetMultithreadProtected(true) };

        let dxgi: IDXGIDevice = device.cast().map_err(win32("IDXGIDevice"))?;
        // SAFETY: `dxgi` est un périphérique DXGI valide.
        let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
            .map_err(win32("CreateDirect3D11DeviceFromDXGIDevice"))?;
        let winrt: IDirect3DDevice = inspectable.cast().map_err(win32("IDirect3DDevice"))?;
        Ok(Self {
            device,
            context,
            winrt,
        })
    }

    /// Périphérique D3D11 (pour l'encodeur FFmpeg).
    pub fn device(&self) -> &ID3D11Device {
        &self.device
    }

    /// Contexte immédiat (copies GPU).
    pub fn context(&self) -> &ID3D11DeviceContext {
        &self.context
    }
}

/// Ce que l'on capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureTarget {
    /// Un écran entier (`HMONITOR`, voir [`crate::monitors::Monitor::handle`]).
    Monitor(isize),
    /// Une fenêtre (`HWND`, voir [`list_windows`]).
    Window(isize),
}

/// Image capturée, transmise au rappel.
#[derive(Debug)]
pub struct CapturedFrame<'a> {
    /// Texture de l'image, BGRA ou scRGB 16 bits en HDR (valide pendant le rappel seulement).
    pub texture: &'a ID3D11Texture2D,
    /// Instant de l'image, en 100 ns sur l'horloge QPC (voir [`crate::com::qpc_now_100ns`]).
    pub time_100ns: i64,
    /// Taille utile de l'image (une fenêtre peut avoir été redimensionnée).
    pub content_size: (u32, u32),
}

/// Session de capture en cours. S'arrête à la destruction.
#[derive(Debug)]
pub struct ScreenCapture {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    size: (u32, u32),
}

impl ScreenCapture {
    /// Vrai si WGC est disponible (Windows 10 1903+).
    pub fn is_supported() -> bool {
        GraphicsCaptureSession::IsSupported().unwrap_or(false)
    }

    /// Démarre la capture de `target`. `on_frame` est appelé sur un thread du pool
    /// Windows pour chaque nouvelle image (uniquement quand le contenu change).
    ///
    /// Le thread appelant doit avoir initialisé COM (voir [`crate::com::ComGuard`]).
    /// `hdr` : images en `R16G16B16A16_FLOAT` (scRGB) au lieu de BGRA 8 bits, pour un
    /// écran en mode HDR (voir [`crate::hdr`]).
    pub fn start<F>(
        device: &D3dDevice,
        target: CaptureTarget,
        hdr: bool,
        on_frame: F,
    ) -> Result<Self>
    where
        F: FnMut(CapturedFrame<'_>) + Send + 'static,
    {
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .map_err(win32("IGraphicsCaptureItemInterop"))?;
        // SAFETY: handles fournis par l'appelant ; un handle invalide fait échouer l'appel.
        let item: GraphicsCaptureItem = unsafe {
            match target {
                CaptureTarget::Monitor(h) => {
                    interop.CreateForMonitor(HMONITOR(h as *mut core::ffi::c_void))
                }
                CaptureTarget::Window(h) => interop.CreateForWindow(isize_to_hwnd(h)),
            }
        }
        .map_err(win32("GraphicsCaptureItem"))?;
        let size = item.Size().map_err(win32("GraphicsCaptureItem.Size"))?;

        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &device.winrt,
            if hdr {
                DirectXPixelFormat::R16G16B16A16Float
            } else {
                DirectXPixelFormat::B8G8R8A8UIntNormalized
            },
            2,
            size,
        )
        .map_err(win32("Direct3D11CaptureFramePool"))?;

        let callback = Arc::new(Mutex::new(on_frame));
        let handler =
            TypedEventHandler::<Direct3D11CaptureFramePool, windows::core::IInspectable>::new(
                move |pool, _| {
                    let Some(pool) = pool.as_ref() else {
                        return Ok(());
                    };
                    let frame = pool.TryGetNextFrame()?;
                    let time = frame.SystemRelativeTime()?.Duration;
                    let content = frame.ContentSize()?;
                    let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
                    // SAFETY: la surface d'une image WGC est une texture D3D11 du périphérique
                    // fourni au pool ; elle reste valide jusqu'à la fermeture de `frame`.
                    let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
                    let mut callback = callback.lock().unwrap_or_else(PoisonError::into_inner);
                    callback(CapturedFrame {
                        texture: &texture,
                        time_100ns: time,
                        content_size: (
                            u32::try_from(content.Width).unwrap_or(0),
                            u32::try_from(content.Height).unwrap_or(0),
                        ),
                    });
                    frame.Close()
                },
            );
        pool.FrameArrived(&handler).map_err(win32("FrameArrived"))?;

        let session = pool
            .CreateCaptureSession(&item)
            .map_err(win32("CreateCaptureSession"))?;
        let _ = session.SetIsBorderRequired(false);
        let _ = session.SetIsCursorCaptureEnabled(true);
        session.StartCapture().map_err(win32("StartCapture"))?;
        Ok(Self {
            session,
            pool,
            size: (
                u32::try_from(size.Width).unwrap_or(0),
                u32::try_from(size.Height).unwrap_or(0),
            ),
        })
    }

    /// Taille de la source au démarrage, en pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }
}

impl Drop for ScreenCapture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// Fenêtre proposée à la capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub handle: isize,
    pub title: String,
    pub size: (u32, u32),
}

/// Fenêtres capturables : visibles, titrées, non masquées (bureaux virtuels, applis
/// suspendues), hors outils et hors 36Wallpapers.
pub fn list_windows() -> Vec<WindowInfo> {
    let mut list: Vec<WindowInfo> = Vec::new();

    unsafe extern "system" fn callback(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` pointe sur `list`, vivante pendant l'appel synchrone d'EnumWindows.
        let list = unsafe { &mut *(data.0 as *mut Vec<WindowInfo>) };
        if let Some(info) = describe_window(hwnd) {
            list.push(info);
        }
        BOOL(1)
    }

    // SAFETY: rappel conforme à WNDENUMPROC, `list` survit à l'appel.
    let _ = unsafe { EnumWindows(Some(callback), LPARAM(&raw mut list as isize)) };
    list
}

fn describe_window(hwnd: HWND) -> Option<WindowInfo> {
    // SAFETY: lectures seules sur un HWND fourni par EnumWindows ; chaque appel tolère
    // une fenêtre détruite entre-temps.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || GetWindow(hwnd, GW_OWNER).is_ok() {
            return None;
        }
        if (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32) & WS_EX_TOOLWINDOW.0 != 0 {
            return None;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
        if pid == GetCurrentProcessId() {
            return None;
        }
        let len = usize::try_from(GetWindowTextLengthW(hwnd))
            .ok()
            .filter(|&l| l > 0)?;
        let mut buf = vec![0u16; len + 1];
        let copied = usize::try_from(GetWindowTextW(hwnd, &mut buf)).unwrap_or(0);
        let title = String::from_utf16_lossy(&buf[..copied.min(len)]);
        let mut rect = RECT::default();
        let _ = GetWindowRect(hwnd, &raw mut rect);
        let size = (
            u32::try_from(rect.right - rect.left).unwrap_or(0),
            u32::try_from(rect.bottom - rect.top).unwrap_or(0),
        );
        (size.0 >= 64 && size.1 >= 64 && !title.trim().is_empty()).then(|| WindowInfo {
            handle: hwnd_to_isize(hwnd),
            title,
            size,
        })
    }
}
