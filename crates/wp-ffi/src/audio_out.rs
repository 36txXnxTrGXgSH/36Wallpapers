//! Lecture du son du fond d'écran (WASAPI partagé) et mesure du son des autres
//! applications (pour baisser le fond quand une autre appli joue : « ducking »).

use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AudioSessionStateActive, IAudioClient,
    IAudioRenderClient, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::core::Interface;

use crate::{FfiError, Result};

/// Tampon WASAPI demandé : 100 ms.
const BUFFER_100NS: i64 = 1_000_000;

/// Canaux fournis par l'appelant (stéréo entrelacé).
const CHANNELS: u16 = 2;

fn win32(context: &'static str) -> impl FnOnce(windows::core::Error) -> FfiError {
    move |source| FfiError::Win32 { context, source }
}

fn default_device() -> Result<IMMDevice> {
    // SAFETY: appels COM standards sur un thread où COM est initialisé.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(win32("MMDeviceEnumerator"))?;
        enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(win32("GetDefaultAudioEndpoint"))
    }
}

/// Sortie son vers le périphérique par défaut, en stéréo `f32` au débit du mixeur
/// Windows (Windows convertit si le périphérique a plus de canaux).
///
/// À utiliser sur un thread où COM est initialisé ([`crate::com::ComGuard`]). Si le
/// périphérique change (casque branché…), les appels échouent : il faut rouvrir.
#[derive(Debug)]
pub struct AudioOutput {
    client: IAudioClient,
    render: IAudioRenderClient,
    sample_rate: u32,
    buffer_frames: u32,
    started: bool,
}

impl AudioOutput {
    /// Ouvre le périphérique de sortie par défaut (non démarré).
    pub fn open_default() -> Result<Self> {
        let device = default_device()?;
        // SAFETY: appels COM standards ; le format de mixage alloué par WASAPI est libéré
        // par CoTaskMemFree juste après lecture de son débit.
        unsafe {
            let client: IAudioClient = device
                .Activate(CLSCTX_ALL, None)
                .map_err(win32("IAudioClient"))?;
            let mix = client.GetMixFormat().map_err(win32("GetMixFormat"))?;
            let sample_rate = (*mix).nSamplesPerSec;
            CoTaskMemFree(Some(mix.cast()));
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
                nChannels: CHANNELS,
                nSamplesPerSec: sample_rate,
                nAvgBytesPerSec: sample_rate * 4 * u32::from(CHANNELS),
                nBlockAlign: 4 * CHANNELS,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    BUFFER_100NS,
                    0,
                    &raw const format,
                    None,
                )
                .map_err(win32("IAudioClient.Initialize"))?;
            let buffer_frames = client.GetBufferSize().map_err(win32("GetBufferSize"))?;
            let render: IAudioRenderClient =
                client.GetService().map_err(win32("IAudioRenderClient"))?;
            Ok(Self {
                client,
                render,
                sample_rate,
                buffer_frames,
                started: false,
            })
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Taille du tampon (images stéréo).
    pub fn buffer_frames(&self) -> u32 {
        self.buffer_frames
    }

    pub fn start(&mut self) -> Result<()> {
        if !self.started {
            // SAFETY: client initialisé.
            unsafe { self.client.Start() }.map_err(win32("IAudioClient.Start"))?;
            self.started = true;
        }
        Ok(())
    }

    /// Arrête la lecture et vide le tampon (ce qui n'a pas été joué est perdu).
    pub fn stop(&mut self) {
        if self.started {
            // SAFETY: client initialisé ; Reset n'est valide qu'arrêté.
            unsafe {
                let _ = self.client.Stop();
                let _ = self.client.Reset();
            }
            self.started = false;
        }
    }

    /// Images en attente de lecture dans le tampon.
    pub fn padding(&self) -> Result<u32> {
        // SAFETY: client initialisé.
        unsafe { self.client.GetCurrentPadding() }.map_err(win32("GetCurrentPadding"))
    }

    /// Ajoute des échantillons stéréo entrelacés ; leur nombre d'images ne doit pas
    /// dépasser la place libre (`buffer_frames - padding`).
    pub fn write(&mut self, samples: &[f32]) -> Result<()> {
        let frames = u32::try_from(samples.len() / usize::from(CHANNELS)).unwrap_or(0);
        if frames == 0 {
            return Ok(());
        }
        // SAFETY: GetBuffer fournit un tampon d'au moins `frames` images de 8 octets
        // (format f32 stéréo négocié) ; on y copie exactement ce nombre d'échantillons
        // puis on le rend par ReleaseBuffer, comme l'exige WASAPI.
        unsafe {
            let data = self
                .render
                .GetBuffer(frames)
                .map_err(win32("IAudioRenderClient.GetBuffer"))?;
            let count = frames as usize * usize::from(CHANNELS);
            std::ptr::copy_nonoverlapping(samples.as_ptr(), data.cast::<f32>(), count);
            self.render
                .ReleaseBuffer(frames, 0)
                .map_err(win32("IAudioRenderClient.ReleaseBuffer"))
        }
    }
}

impl Drop for AudioOutput {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Mesure du son joué par les **autres** applications sur le périphérique par défaut.
#[derive(Debug)]
pub struct OtherAppsMeter {
    manager: IAudioSessionManager2,
    own_pid: u32,
}

impl OtherAppsMeter {
    pub fn open_default() -> Result<Self> {
        let device = default_device()?;
        // SAFETY: activation COM standard.
        let manager: IAudioSessionManager2 =
            unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(win32("IAudioSessionManager2"))?;
        Ok(Self {
            manager,
            own_pid: std::process::id(),
        })
    }

    /// Crête instantanée (0..1) la plus forte parmi les sessions actives des autres
    /// processus (sons système exclus).
    pub fn peak(&self) -> Result<f32> {
        let mut peak = 0.0f32;
        // SAFETY: interfaces COM obtenues du gestionnaire de sessions ; chaque appel est
        // un accès en lecture sans pointeur brut.
        unsafe {
            let sessions = self
                .manager
                .GetSessionEnumerator()
                .map_err(win32("GetSessionEnumerator"))?;
            let count = sessions.GetCount().map_err(win32("GetCount"))?;
            for i in 0..count {
                let Ok(control) = sessions.GetSession(i) else {
                    continue;
                };
                if control.GetState().ok() != Some(AudioSessionStateActive) {
                    continue;
                }
                let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                // S_OK (0) = session des sons système.
                if control2.IsSystemSoundsSession().0 == 0 {
                    continue;
                }
                if control2.GetProcessId().ok() == Some(self.own_pid) {
                    continue;
                }
                if let Ok(meter) = control.cast::<IAudioMeterInformation>()
                    && let Ok(value) = meter.GetPeakValue()
                {
                    peak = peak.max(value);
                }
            }
        }
        Ok(peak)
    }
}
