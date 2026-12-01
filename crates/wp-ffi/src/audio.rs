//! Capture du son (WASAPI) :
//! - son système (« loopback ») : ce que l'on entend dans les haut-parleurs ou le casque,
//!   sans pilote ni câble virtuel ;
//! - micro (ou toute entrée).
//!
//! Le périphérique est celui par défaut, ou celui choisi par son identifiant
//! ([`list_devices`]).

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    DEVICE_STATE_ACTIVE, EDataFlow, IAudioCaptureClient, IAudioClient, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eCapture,
    eConsole, eRender,
};
use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
use windows::Win32::Media::Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT};
use windows::Win32::System::Com::STGM_READ;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::core::{HSTRING, PCWSTR};

use crate::{FfiError, Result};

/// Tampon WASAPI demandé : 200 ms, large marge si le thread de lecture prend du retard.
const BUFFER_100NS: i64 = 2_000_000;

fn win32(context: &'static str) -> impl FnOnce(windows::core::Error) -> FfiError {
    move |source| FfiError::Win32 { context, source }
}

/// Format des échantillons fournis par le périphérique.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SampleKind {
    F32,
    I16,
    I24,
    I32,
}

/// Capture loopback du périphérique de sortie par défaut.
///
/// Les échantillons sont rendus en `f32` entrelacés, quel que soit le format natif.
/// À utiliser sur un thread où COM est initialisé ([`crate::com::ComGuard`]).
#[derive(Debug)]
pub struct LoopbackCapture {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    kind: SampleKind,
    channels: u16,
    sample_rate: u32,
    block_align: usize,
}

/// Sens d'un périphérique audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioFlow {
    /// Sortie (haut-parleurs, casque) : capturée en loopback.
    Output,
    /// Entrée (micro).
    Input,
}

impl AudioFlow {
    fn data_flow(self) -> EDataFlow {
        match self {
            Self::Output => eRender,
            Self::Input => eCapture,
        }
    }
}

/// Un périphérique audio actif.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    /// Identifiant Windows (stable).
    pub id: String,
    /// Nom affiché (« Haut-parleurs (Realtek…) »).
    pub name: String,
    /// Périphérique par défaut de Windows.
    pub default: bool,
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    // SAFETY: création COM standard sur un thread initialisé.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
        .map_err(win32("MMDeviceEnumerator"))
}

fn device_id(device: &IMMDevice) -> Option<String> {
    // SAFETY: GetId alloue une chaîne libérée par CoTaskMemFree après copie.
    unsafe {
        let id = device.GetId().ok()?;
        let text = id.to_string().ok();
        CoTaskMemFree(Some(id.0.cast()));
        text
    }
}

fn device_name(device: &IMMDevice) -> Option<String> {
    // SAFETY: magasin de propriétés en lecture ; la chaîne allouée par
    // PropVariantToStringAlloc est libérée par CoTaskMemFree après copie.
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let value = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
        let text = PropVariantToStringAlloc(&value).ok()?;
        let name = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        name
    }
}

/// Périphériques actifs d'un sens donné (à appeler sur un thread où COM est initialisé).
pub fn list_devices(flow: AudioFlow) -> Result<Vec<AudioDevice>> {
    let enumerator = enumerator()?;
    // SAFETY: énumération COM standard ; chaque élément est lu puis relâché.
    unsafe {
        let default = enumerator
            .GetDefaultAudioEndpoint(flow.data_flow(), eConsole)
            .ok()
            .and_then(|d| device_id(&d));
        let collection = enumerator
            .EnumAudioEndpoints(flow.data_flow(), DEVICE_STATE_ACTIVE)
            .map_err(win32("EnumAudioEndpoints"))?;
        let count = collection.GetCount().map_err(win32("GetCount"))?;
        let mut devices = Vec::new();
        for i in 0..count {
            let Ok(device) = collection.Item(i) else {
                continue;
            };
            let Some(id) = device_id(&device) else {
                continue;
            };
            devices.push(AudioDevice {
                name: device_name(&device).unwrap_or_else(|| id.clone()),
                default: default.as_deref() == Some(id.as_str()),
                id,
            });
        }
        Ok(devices)
    }
}

impl LoopbackCapture {
    /// Ouvre le périphérique de sortie par défaut en mode loopback (non démarré).
    pub fn open_default() -> Result<Self> {
        Self::open(AudioFlow::Output, None)
    }

    /// Ouvre un périphérique : sortie (en loopback) ou entrée (micro), celui par défaut
    /// (`device` = `None`) ou celui d'identifiant `device`. Non démarré.
    pub fn open(flow: AudioFlow, device: Option<&str>) -> Result<Self> {
        let enumerator = enumerator()?;
        // SAFETY: appels COM standards sur un thread initialisé ; chaque pointeur de format
        // alloué par WASAPI est libéré par CoTaskMemFree avant de quitter ce bloc.
        unsafe {
            let device = match device {
                Some(id) => enumerator
                    .GetDevice(PCWSTR(HSTRING::from(id).as_ptr()))
                    .map_err(win32("GetDevice"))?,
                None => enumerator
                    .GetDefaultAudioEndpoint(flow.data_flow(), eConsole)
                    .map_err(win32("GetDefaultAudioEndpoint"))?,
            };
            let client: IAudioClient = device
                .Activate(CLSCTX_ALL, None)
                .map_err(win32("IAudioClient"))?;
            let format_ptr = client.GetMixFormat().map_err(win32("GetMixFormat"))?;
            let format: WAVEFORMATEX = *format_ptr;
            let kind = sample_kind(format_ptr);
            let flags = match flow {
                AudioFlow::Output => AUDCLNT_STREAMFLAGS_LOOPBACK,
                AudioFlow::Input => 0,
            };
            let init = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                BUFFER_100NS,
                0,
                format_ptr,
                None,
            );
            CoTaskMemFree(Some(format_ptr.cast()));
            init.map_err(win32("IAudioClient.Initialize"))?;
            let kind = kind.ok_or(FfiError::DesktopNotFound("format audio non pris en charge"))?;
            let capture: IAudioCaptureClient =
                client.GetService().map_err(win32("IAudioCaptureClient"))?;
            Ok(Self {
                client,
                capture,
                kind,
                channels: format.nChannels,
                sample_rate: format.nSamplesPerSec,
                block_align: usize::from(format.nBlockAlign),
            })
        }
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn start(&self) -> Result<()> {
        // SAFETY: client initialisé.
        unsafe { self.client.Start() }.map_err(win32("IAudioClient.Start"))
    }

    /// Ajoute à `out` tous les échantillons disponibles (f32 entrelacés). Renvoie le nombre
    /// d'images (échantillons par canal) lus. Non bloquant.
    ///
    /// Attention : quand aucun son ne joue, Windows ne fournit **rien** (pas même du
    /// silence) ; c'est à l'appelant de combler ces trous d'après l'horloge.
    pub fn read(&mut self, out: &mut Vec<f32>) -> Result<usize> {
        let mut total = 0;
        loop {
            // SAFETY: client démarré ; les tampons obtenus par GetBuffer sont lus puis
            // rendus par ReleaseBuffer avant l'appel suivant, comme l'exige WASAPI.
            unsafe {
                let available = self
                    .capture
                    .GetNextPacketSize()
                    .map_err(win32("GetNextPacketSize"))?;
                if available == 0 {
                    return Ok(total);
                }
                let mut data = std::ptr::null_mut();
                let mut frames = 0u32;
                let mut flags = 0u32;
                self.capture
                    .GetBuffer(&raw mut data, &raw mut frames, &raw mut flags, None, None)
                    .map_err(win32("GetBuffer"))?;
                let count = frames as usize * usize::from(self.channels);
                if flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data.is_null() {
                    out.extend(std::iter::repeat_n(0.0, count));
                } else {
                    let bytes =
                        std::slice::from_raw_parts(data, frames as usize * self.block_align);
                    convert(self.kind, bytes, count, out);
                }
                self.capture
                    .ReleaseBuffer(frames)
                    .map_err(win32("ReleaseBuffer"))?;
                total += frames as usize;
            }
        }
    }
}

impl Drop for LoopbackCapture {
    fn drop(&mut self) {
        // SAFETY: arrêt d'un client initialisé (sans effet s'il n'a pas démarré).
        let _ = unsafe { self.client.Stop() };
    }
}

/// Déduit le format d'échantillon du format de mixage.
///
/// # Safety
/// `format` doit pointer sur un WAVEFORMATEX valide (éventuellement étendu).
unsafe fn sample_kind(format: *const WAVEFORMATEX) -> Option<SampleKind> {
    // SAFETY: garanti par l'appelant ; la forme étendue n'est lue que si le tag l'annonce.
    let (tag, bits) = unsafe { (u32::from((*format).wFormatTag), (*format).wBitsPerSample) };
    let float = if tag == WAVE_FORMAT_EXTENSIBLE {
        // SAFETY: tag EXTENSIBLE → la structure est un WAVEFORMATEXTENSIBLE complet.
        let sub = unsafe {
            std::ptr::read_unaligned(&raw const (*format.cast::<WAVEFORMATEXTENSIBLE>()).SubFormat)
        };
        if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
            true
        } else if sub == KSDATAFORMAT_SUBTYPE_PCM {
            false
        } else {
            return None;
        }
    } else {
        tag == WAVE_FORMAT_IEEE_FLOAT
    };
    match (float, bits) {
        (true, 32) => Some(SampleKind::F32),
        (false, 16) => Some(SampleKind::I16),
        (false, 24) => Some(SampleKind::I24),
        (false, 32) => Some(SampleKind::I32),
        _ => None,
    }
}

/// Convertit `count` échantillons bruts en f32 [-1, 1].
fn convert(kind: SampleKind, bytes: &[u8], count: usize, out: &mut Vec<f32>) {
    #[allow(clippy::cast_precision_loss)] // conversion audio standard
    match kind {
        SampleKind::F32 => out.extend(
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .take(count)
                .map(|b| f32::from_le_bytes(*b)),
        ),
        SampleKind::I16 => out.extend(
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .take(count)
                .map(|b| f32::from(i16::from_le_bytes(*b)) / 32_768.0),
        ),
        SampleKind::I24 => out.extend(bytes.as_chunks::<3>().0.iter().take(count).map(|b| {
            let v = i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8;
            v as f32 / 8_388_608.0
        })),
        SampleKind::I32 => out.extend(
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .take(count)
                .map(|b| i32::from_le_bytes(*b) as f32 / 2_147_483_648.0),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions() {
        let mut out = Vec::new();
        convert(SampleKind::I16, &[0x00, 0x80, 0xff, 0x7f], 2, &mut out);
        assert_eq!(out[0], -1.0);
        assert!((out[1] - 1.0).abs() < 1e-4);
        out.clear();
        convert(SampleKind::I24, &[0x00, 0x00, 0x80], 1, &mut out);
        assert_eq!(out[0], -1.0);
        out.clear();
        convert(SampleKind::F32, &0.5f32.to_le_bytes(), 1, &mut out);
        assert_eq!(out[0], 0.5);
    }

    #[test]
    fn lists_devices() {
        let _com = crate::com::ComGuard::init_mta().unwrap();
        for flow in [AudioFlow::Output, AudioFlow::Input] {
            let devices = list_devices(flow).unwrap();
            println!("{flow:?} : {devices:?}");
            assert!(devices.iter().filter(|d| d.default).count() <= 1);
        }
    }
}
