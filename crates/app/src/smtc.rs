//! Our single Windows media-controls entry, tied to the main window. WebView2's own entries are
//! turned off (`HardwareMediaKeyHandling`), so media keys and the taskbar flyout come here.

use windows::{
    Foundation::{TimeSpan, TypedEventHandler, Uri},
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsButton,
        SystemMediaTransportControlsButtonPressedEventArgs, SystemMediaTransportControlsTimelineProperties,
    },
    Storage::Streams::RandomAccessStreamReference,
    Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
    core::{HSTRING, Result, factory},
};

pub struct Smtc {
    c: SystemMediaTransportControls,
    meta_key: String,
}

impl Smtc {
    pub fn new(hwnd: isize, on_button: impl Fn(&'static str) + Send + Sync + 'static) -> Result<Self> {
        let interop = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let c: SystemMediaTransportControls = unsafe { interop.GetForWindow(HWND(hwnd as *mut core::ffi::c_void))? };
        c.SetIsEnabled(true)?;
        c.SetIsPlayEnabled(true)?;
        c.SetIsPauseEnabled(true)?;
        c.SetIsNextEnabled(false)?;
        c.SetIsPreviousEnabled(false)?;
        c.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
        c.ButtonPressed(&TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(
            move |_, args| {
                if let Some(a) = args.as_ref() {
                    let name = match a.Button()? {
                        SystemMediaTransportControlsButton::Play => "play",
                        SystemMediaTransportControlsButton::Pause => "pause",
                        SystemMediaTransportControlsButton::Next => "next",
                        SystemMediaTransportControlsButton::Previous => "previous",
                        SystemMediaTransportControlsButton::Stop => "pause",
                        _ => return Ok(()),
                    };
                    on_button(name);
                }
                Ok(())
            },
        ))?;
        Ok(Self { c, meta_key: String::new() })
    }

    pub fn set_status(&self, playing: Option<bool>) -> Result<()> {
        self.c.SetPlaybackStatus(match playing {
            Some(true) => MediaPlaybackStatus::Playing,
            Some(false) => MediaPlaybackStatus::Paused,
            None => MediaPlaybackStatus::Closed,
        })
    }

    pub fn set_buttons(&self, next: bool, previous: bool) -> Result<()> {
        self.c.SetIsNextEnabled(next)?;
        self.c.SetIsPreviousEnabled(previous)
    }

    /// Updates title, artist and artwork when they changed. Only https artwork is handed to
    /// Windows (it fetches the image itself).
    pub fn set_meta(&mut self, title: &str, artist: &str, art: Option<&str>) -> Result<()> {
        let key = format!("{title}\u{1}{artist}\u{1}{art:?}");
        if key == self.meta_key {
            return Ok(());
        }
        let du = self.c.DisplayUpdater()?;
        du.SetType(MediaPlaybackType::Music)?;
        let mp = du.MusicProperties()?;
        mp.SetTitle(&HSTRING::from(title))?;
        mp.SetArtist(&HSTRING::from(artist))?;
        match art.filter(|u| u.starts_with("https://")) {
            Some(url) => du.SetThumbnail(&RandomAccessStreamReference::CreateFromUri(&Uri::CreateUri(&HSTRING::from(url))?)?)?,
            None => du.SetThumbnail(None)?,
        }
        du.Update()?;
        self.meta_key = key;
        Ok(())
    }

    pub fn set_timeline(&self, position_s: f64, duration_s: f64) -> Result<()> {
        if !(duration_s.is_finite() && position_s.is_finite() && duration_s > 0.0) {
            return Ok(());
        }
        let t = SystemMediaTransportControlsTimelineProperties::new()?;
        let ts = |s: f64| TimeSpan { Duration: (s.max(0.0) * 10_000_000.0) as i64 };
        t.SetStartTime(ts(0.0))?;
        t.SetEndTime(ts(duration_s))?;
        t.SetMinSeekTime(ts(0.0))?;
        t.SetMaxSeekTime(ts(duration_s))?;
        t.SetPosition(ts(position_s.min(duration_s)))?;
        self.c.UpdateTimelineProperties(&t)
    }

    /// (status, title) as Windows has them, for the self-test.
    pub fn snapshot(&self) -> (String, String) {
        let status = match self.c.PlaybackStatus() {
            Ok(MediaPlaybackStatus::Playing) => "playing",
            Ok(MediaPlaybackStatus::Paused) => "paused",
            Ok(MediaPlaybackStatus::Closed) => "closed",
            Ok(_) => "other",
            Err(_) => "error",
        };
        let title = self
            .c
            .DisplayUpdater()
            .and_then(|d| d.MusicProperties())
            .and_then(|m| m.Title())
            .map(|h| h.to_string_lossy())
            .unwrap_or_default();
        (status.into(), title)
    }
}
