//! Our single Windows media-controls entry, tied to the app window.

use windows::{
    Foundation::{TimeSpan, TypedEventHandler, Uri},
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
        SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    },
    Storage::Streams::RandomAccessStreamReference,
    Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
    core::{HSTRING, Result, factory},
};

pub struct Smtc {
    c: SystemMediaTransportControls,
}

impl Smtc {
    pub fn new(hwnd: isize, on_button: impl Fn(&'static str) + Send + Sync + 'static) -> Result<Self> {
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let c: SystemMediaTransportControls =
            unsafe { interop.GetForWindow(HWND(hwnd as *mut core::ffi::c_void))? };
        c.SetIsEnabled(true)?;
        c.SetIsPlayEnabled(true)?;
        c.SetIsPauseEnabled(true)?;
        c.SetIsNextEnabled(true)?;
        c.SetIsPreviousEnabled(true)?;
        c.SetPlaybackStatus(MediaPlaybackStatus::Stopped)?;
        c.ButtonPressed(&TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            if let Some(a) = args.as_ref() {
                let name = match a.Button()? {
                    SystemMediaTransportControlsButton::Play => "play",
                    SystemMediaTransportControlsButton::Pause => "pause",
                    SystemMediaTransportControlsButton::Next => "next",
                    SystemMediaTransportControlsButton::Previous => "previous",
                    SystemMediaTransportControlsButton::Stop => "stop",
                    _ => "other",
                };
                on_button(name);
            }
            Ok(())
        }))?;
        Ok(Self { c })
    }

    pub fn set_playing(&self, playing: bool) -> Result<()> {
        self.c.SetPlaybackStatus(if playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        })
    }

    pub fn set_meta(&self, title: &str, artist: &str, art: Option<&str>) -> Result<()> {
        let du = self.c.DisplayUpdater()?;
        du.SetType(MediaPlaybackType::Music)?;
        let mp = du.MusicProperties()?;
        mp.SetTitle(&HSTRING::from(title))?;
        mp.SetArtist(&HSTRING::from(artist))?;
        if let Some(url) = art {
            let uri = Uri::CreateUri(&HSTRING::from(url))?;
            du.SetThumbnail(&RandomAccessStreamReference::CreateFromUri(&uri)?)?;
        } else {
            du.SetThumbnail(None)?;
        }
        du.Update()
    }

    pub fn set_timeline(&self, position_s: f64, duration_s: f64) -> Result<()> {
        if !(duration_s.is_finite() && position_s.is_finite()) {
            return Ok(());
        }
        let t = SystemMediaTransportControlsTimelineProperties::new()?;
        let ts = |s: f64| TimeSpan { Duration: (s * 10_000_000.0) as i64 };
        t.SetStartTime(ts(0.0))?;
        t.SetEndTime(ts(duration_s))?;
        t.SetMinSeekTime(ts(0.0))?;
        t.SetMaxSeekTime(ts(duration_s))?;
        t.SetPosition(ts(position_s))?;
        self.c.UpdateTimelineProperties(&t)
    }
}
