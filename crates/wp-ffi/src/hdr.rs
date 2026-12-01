//! HDR : détection des écrans en mode HDR (DXGI) et conversion des images capturées
//! (scRGB 16 bits flottants) en HDR10 (BT.2020, PQ, YUV 4:2:0 10 bits) sur le GPU.
//!
//! Quand le HDR de Windows est actif sur un écran, la capture WGC peut fournir l'image en
//! `R16G16B16A16_FLOAT` « scRGB » : primaires BT.709, linéaire, 1,0 = 80 nits, valeurs
//! au-delà de 1 pour les hautes lumières. Le HDR10 attendu par les lecteurs est en
//! primaires BT.2020, courbe PQ (SMPTE ST 2084) et YUV 4:2:0 10 bits (P010). Deux passes
//! de pixel shader écrivent directement les plans Y et UV d'une texture P010.

use windows::Win32::Graphics::Direct3D::D3D_SRV_DIMENSION_TEXTURE2D;
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BUFFER_DESC, D3D11_RENDER_TARGET_VIEW_DESC,
    D3D11_RENDER_TARGET_VIEW_DESC_0, D3D11_RTV_DIMENSION_TEXTURE2DARRAY,
    D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_TEX2D_ARRAY_RTV,
    D3D11_TEX2D_SRV, D3D11_USAGE_DEFAULT, D3D11_VIEWPORT, ID3D11Buffer, ID3D11Device,
    ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView, ID3D11ShaderResourceView,
    ID3D11Texture2D, ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R16G16_UNORM,
    DXGI_FORMAT_R16G16B16A16_FLOAT,
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
use windows::core::{Interface, PCSTR, s};

use crate::{FfiError, Result};

fn win32(context: &'static str) -> impl FnOnce(windows::core::Error) -> FfiError {
    move |source| FfiError::Win32 { context, source }
}

/// Caractéristiques d'un écran en mode HDR.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HdrDisplay {
    /// Luminance maximale annoncée par l'écran (nits).
    pub max_nits: f32,
}

/// L'écran `monitor` (handle `HMONITOR`) est-il en mode HDR ?
pub fn monitor_hdr(monitor: isize) -> Option<HdrDisplay> {
    // SAFETY: énumération DXGI en lecture seule ; interfaces relâchées à la sortie.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut a = 0;
        while let Ok(adapter) = factory.EnumAdapters1(a) {
            let mut o = 0;
            while let Ok(output) = adapter.EnumOutputs(o) {
                if let Ok(output6) = output.cast::<IDXGIOutput6>()
                    && let Ok(desc) = output6.GetDesc1()
                    && desc.Monitor.0 as isize == monitor
                {
                    return (desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)
                        .then_some(HdrDisplay {
                            max_nits: desc.MaxLuminance,
                        });
                }
                o += 1;
            }
            a += 1;
        }
        None
    }
}

/// La cible de capture (écran, ou écran qui contient la fenêtre) est-elle en HDR ?
pub fn target_hdr(target: crate::capture::CaptureTarget) -> Option<HdrDisplay> {
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
    let monitor = match target {
        crate::capture::CaptureTarget::Monitor(h) => h,
        crate::capture::CaptureTarget::Window(h) => {
            // SAFETY: HWND quelconque ; l'écran le plus proche est renvoyé.
            let m = unsafe {
                MonitorFromWindow(crate::util::isize_to_hwnd(h), MONITOR_DEFAULTTONEAREST)
            };
            m.0 as isize
        }
    };
    monitor_hdr(monitor)
}

/// Shaders de conversion scRGB → HDR10 (plans Y et UV d'une texture P010).
const SHADERS: &str = r"
Texture2D<float4> src : register(t0);
cbuffer Params : register(b0) { int2 origin; int2 size; };

float4 vs(uint id : SV_VertexID) : SV_Position {
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}

// scRGB (BT.709 linéaire, 1 = 80 nits) -> R'G'B' BT.2020 encodé PQ (0..1).
float3 to_pq2020(float3 c) {
    c = max(c, 0.0);
    float3 bt2020 = float3(
        dot(float3(0.6274, 0.3293, 0.0433), c),
        dot(float3(0.0691, 0.9195, 0.0114), c),
        dot(float3(0.0164, 0.0880, 0.8956), c));
    float3 l = saturate(bt2020 * (80.0 / 10000.0));
    const float m1 = 0.1593017578125, m2 = 78.84375;
    const float c1 = 0.8359375, c2 = 18.8515625, c3 = 18.6875;
    float3 p = pow(l, m1);
    return pow((c1 + c2 * p) / (1.0 + c3 * p), m2);
}

float3 load_pq(int2 p) {
    p = clamp(p, int2(0, 0), size - 1);
    return to_pq2020(src.Load(int3(origin + p, 0)).rgb);
}

// Plan Y : luminance BT.2020 (non constante), plage limitée 10 bits (64..940).
float ps_y(float4 pos : SV_Position) : SV_Target {
    float3 c = load_pq(int2(pos.xy));
    float y = dot(float3(0.2627, 0.6780, 0.0593), c);
    return (64.0 + 876.0 * y) * 64.0 / 65535.0;
}

// Plan UV : chrominance sur 2x2 pixels, plage limitée 10 bits (64..960).
float2 ps_uv(float4 pos : SV_Position) : SV_Target {
    int2 p = int2(pos.xy) * 2;
    float3 c = (load_pq(p) + load_pq(p + int2(1, 0)) + load_pq(p + int2(0, 1)) + load_pq(p + int2(1, 1))) * 0.25;
    float y = dot(float3(0.2627, 0.6780, 0.0593), c);
    float cb = (c.b - y) / 1.8814;
    float cr = (c.r - y) / 1.4746;
    return (float2(512.0, 512.0) + 896.0 * float2(cb, cr)) * 64.0 / 65535.0;
}
";

fn compile(entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
    let mut code = None;
    let mut errors = None;
    // SAFETY: source et noms valides pendant l'appel ; blobs de sortie gérés par COM.
    let result = unsafe {
        D3DCompile(
            SHADERS.as_ptr().cast(),
            SHADERS.len(),
            s!("hdr10"),
            None,
            None,
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &raw mut code,
            Some(&raw mut errors),
        )
    };
    if let Err(err) = result {
        if let Some(errors) = errors {
            // SAFETY: le blob d'erreurs contient un texte ASCII de la taille annoncée.
            let text = unsafe {
                String::from_utf8_lossy(std::slice::from_raw_parts(
                    errors.GetBufferPointer().cast::<u8>(),
                    errors.GetBufferSize(),
                ))
                .into_owned()
            };
            tracing::error!(%text, "compilation du shader HDR");
        }
        return Err(FfiError::Win32 {
            context: "D3DCompile",
            source: err,
        });
    }
    code.ok_or(FfiError::DesktopNotFound("shader HDR vide"))
}

fn bytes(blob: &ID3DBlob) -> &[u8] {
    // SAFETY: tampon détenu par le blob, vivant aussi longtemps que lui.
    unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
    }
}

/// Convertisseur scRGB → HDR10 P010 sur le périphérique de capture.
#[derive(Debug)]
pub struct Hdr10Converter {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps_y: ID3D11PixelShader,
    ps_uv: ID3D11PixelShader,
    params: ID3D11Buffer,
}

// SAFETY: le périphérique est protégé en multithread (`D3dDevice`) ; le convertisseur
// n'est utilisé que par le thread de capture.
unsafe impl Send for Hdr10Converter {}

impl Hdr10Converter {
    pub fn new(device: &crate::capture::D3dDevice) -> Result<Self> {
        let vs_code = compile(s!("vs"), s!("vs_5_0"))?;
        let y_code = compile(s!("ps_y"), s!("ps_5_0"))?;
        let uv_code = compile(s!("ps_uv"), s!("ps_5_0"))?;
        let d = device.device().clone();
        // SAFETY: création de ressources D3D11 à partir de bytecode compilé ci-dessus.
        unsafe {
            let mut vs = None;
            d.CreateVertexShader(bytes(&vs_code), None, Some(&raw mut vs))
                .map_err(win32("CreateVertexShader"))?;
            let mut ps_y = None;
            d.CreatePixelShader(bytes(&y_code), None, Some(&raw mut ps_y))
                .map_err(win32("CreatePixelShader Y"))?;
            let mut ps_uv = None;
            d.CreatePixelShader(bytes(&uv_code), None, Some(&raw mut ps_uv))
                .map_err(win32("CreatePixelShader UV"))?;
            let mut params = None;
            d.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: 16,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&raw mut params),
            )
            .map_err(win32("CreateBuffer"))?;
            Ok(Self {
                context: device.context().clone(),
                device: d,
                vs: vs.ok_or(FfiError::DesktopNotFound("vertex shader"))?,
                ps_y: ps_y.ok_or(FfiError::DesktopNotFound("pixel shader Y"))?,
                ps_uv: ps_uv.ok_or(FfiError::DesktopNotFound("pixel shader UV"))?,
                params: params.ok_or(FfiError::DesktopNotFound("constantes"))?,
            })
        }
    }

    /// Convertit la zone `size` de `source` (scRGB) commençant en `origin` dans la
    /// tranche `slice` de `target` (P010, même taille que `size`).
    pub fn convert(
        &self,
        source: &ID3D11Texture2D,
        origin: (u32, u32),
        target: &ID3D11Texture2D,
        slice: u32,
        size: (u32, u32),
    ) -> Result<()> {
        // SAFETY: vues créées sur des textures valides du même périphérique ; le contexte
        // immédiat est protégé en multithread. Les vues sont relâchées à la fin du bloc.
        unsafe {
            let mut srv: Option<ID3D11ShaderResourceView> = None;
            self.device
                .CreateShaderResourceView(
                    source,
                    Some(&D3D11_SHADER_RESOURCE_VIEW_DESC {
                        Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
                        ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                        Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                            Texture2D: D3D11_TEX2D_SRV {
                                MostDetailedMip: 0,
                                MipLevels: 1,
                            },
                        },
                    }),
                    Some(&raw mut srv),
                )
                .map_err(win32("CreateShaderResourceView"))?;
            let rtv = |format| -> Result<ID3D11RenderTargetView> {
                let mut view = None;
                self.device
                    .CreateRenderTargetView(
                        target,
                        Some(&D3D11_RENDER_TARGET_VIEW_DESC {
                            Format: format,
                            ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2DARRAY,
                            Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 {
                                Texture2DArray: D3D11_TEX2D_ARRAY_RTV {
                                    MipSlice: 0,
                                    FirstArraySlice: slice,
                                    ArraySize: 1,
                                },
                            },
                        }),
                        Some(&raw mut view),
                    )
                    .map_err(win32("CreateRenderTargetView (P010)"))?;
                view.ok_or(FfiError::DesktopNotFound("vue P010"))
            };
            let rtv_y = rtv(DXGI_FORMAT_R16_UNORM)?;
            let rtv_uv = rtv(DXGI_FORMAT_R16G16_UNORM)?;

            let ctx = &self.context;
            let constants: [i32; 4] = [
                i32::try_from(origin.0).unwrap_or(0),
                i32::try_from(origin.1).unwrap_or(0),
                i32::try_from(size.0).unwrap_or(1),
                i32::try_from(size.1).unwrap_or(1),
            ];
            ctx.UpdateSubresource(&self.params, 0, None, constants.as_ptr().cast(), 0, 0);
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShaderResources(0, Some(&[srv]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.params.clone())]));
            #[allow(clippy::cast_precision_loss)]
            let viewport = |w: u32, h: u32| D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: w as f32,
                Height: h as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            // Plan Y, pleine taille.
            ctx.OMSetRenderTargets(Some(&[Some(rtv_y)]), None);
            ctx.RSSetViewports(Some(&[viewport(size.0, size.1)]));
            ctx.PSSetShader(&self.ps_y, None);
            ctx.Draw(3, 0);
            // Plan UV, demi-taille.
            ctx.OMSetRenderTargets(Some(&[Some(rtv_uv)]), None);
            ctx.RSSetViewports(Some(&[viewport(size.0 / 2, size.1 / 2)]));
            ctx.PSSetShader(&self.ps_uv, None);
            ctx.Draw(3, 0);
            ctx.OMSetRenderTargets(None, None);
            ctx.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_hdr_monitors() {
        for m in crate::monitors::enumerate().unwrap() {
            println!("{} : {:?}", m.name, monitor_hdr(m.handle));
        }
    }

    #[test]
    fn shaders_compile() {
        for (entry, target) in [
            (s!("vs"), s!("vs_5_0")),
            (s!("ps_y"), s!("ps_5_0")),
            (s!("ps_uv"), s!("ps_5_0")),
        ] {
            compile(entry, target).unwrap();
        }
    }
}
