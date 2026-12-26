//! A stopped output device can take longer to start than VLC allows for
//! opening audio. Wait for the shared mixer to consume silence before starting
//! the media clock. Only playback and file-launch workers wait here.
use std::time::{Duration, Instant};
use windows::Win32::{Media::Audio::*, System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL}};

const MAX_WAIT: Duration = Duration::from_millis(1500);

pub(super) struct LeadIn {
    client: IAudioClient,
    since: Instant,
}

impl LeadIn {
    pub fn finished(&self, pos: i64, playing: bool) -> bool {
        !playing || pos >= 250 || self.since.elapsed() >= Duration::from_secs(2)
    }
}

impl Drop for LeadIn {
    fn drop(&mut self) { unsafe { let _ = self.client.Stop(); } }
}

fn ready(total: u32, queued: u32) -> bool {
    total > 0 && total.saturating_sub(queued) >= total.div_ceil(4)
}

/// Failure to open the extra stream must not prevent VLC's own output from starting.
pub(super) fn prime(cancelled: impl Fn() -> bool) -> Option<LeadIn> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let endpoint = devices.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let client: IAudioClient = endpoint.Activate(CLSCTX_ALL, None).ok()?;
        let format = client.GetMixFormat().ok()?;
        let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_NOPERSIST,
            800_000, 0, format, None); // 80 ms, usually ready after about two engine periods
        CoTaskMemFree(Some(format.cast()));
        init.ok()?;
        let frames = client.GetBufferSize().ok()?;
        if frames == 0 || cancelled() { return None; }
        let output: IAudioRenderClient = client.GetService().ok()?;
        output.GetBuffer(frames).ok()?;
        output.ReleaseBuffer(frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32).ok()?;
        client.Start().ok()?;
        let lead = LeadIn { client, since: Instant::now() };
        while !ready(frames, lead.client.GetCurrentPadding().ok()?) {
            if cancelled() || lead.since.elapsed() >= MAX_WAIT { return None; }
            std::thread::sleep(Duration::from_millis(4));
        }
        Some(lead)
    }
}

/// ShellExecute still chooses and launches the user's usual program. Only
/// prime for media whose actual "open" handler is VLC, never a browser,
/// editor (including .ts source files) or a different media player.
pub(crate) fn before_open(path: &std::path::Path) -> Option<impl Drop> {
    use windows_sys::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_NOTRUNCATE, ASSOCSTR_EXECUTABLE};
    if !cfg!(feature = "explorer11") { return None; }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    super::kind(&ext)?;
    let mut buffer = [0u16; 1024];
    let mut n = buffer.len() as u32;
    let query = crate::w(&format!(".{ext}"));
    let hr = unsafe { AssocQueryStringW(ASSOCF_NOTRUNCATE, ASSOCSTR_EXECUTABLE, query.as_ptr(),
        windows_sys::w!("open"), buffer.as_mut_ptr(), &mut n) };
    if hr != 0 || !is_vlc(&crate::wstr(buffer.as_ptr())) { return None; }
    prime(|| false)
}

fn is_vlc(executable: &str) -> bool {
    std::path::Path::new(executable).file_name().is_some_and(|name| name.eq_ignore_ascii_case("vlc.exe"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_vlc_launches_get_the_audio_lead_in() {
        assert!(is_vlc(r"C:\Program Files\VideoLAN\VLC\VLC.EXE"));
        assert!(!is_vlc(r"C:\Apps\mpv.exe"));
        assert!(!is_vlc(r"C:\Apps\other-vlc.exe"));
        assert!(!is_vlc(""));
    }

    #[test]
    fn wait_for_real_mixer_progress() {
        assert!(!ready(0, 0));
        assert!(!ready(3840, 3840));
        assert!(!ready(3840, 3360));
        assert!(ready(3840, 2880));
        assert!(ready(3840, 0));
    }
}
