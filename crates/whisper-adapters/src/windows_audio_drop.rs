//! OLE file-drop adapter for the desktop import card.
//!
//! Unsafe Windows calls and the COM implementation are deliberately confined to
//! this module. The callback copies at most one path into a bounded channel; path
//! validation and application selection happen later on the UI thread.

#![allow(unsafe_code)]

use std::{
    ffi::OsString,
    marker::PhantomData,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    },
    thread::ThreadId,
};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, POINTL, RECT},
        Graphics::Gdi::ScreenToClient,
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL},
            Ole::{
                CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget,
                IDropTarget_Impl, OleInitialize, OleUninitialize, RegisterDragDrop,
                ReleaseStgMedium, RevokeDragDrop,
            },
        },
        UI::{
            HiDpi::GetDpiForWindow,
            Shell::{DragQueryFileW, HDROP},
            WindowsAndMessaging::GetClientRect,
        },
    },
    core::{Ref, implement},
};

const DROP_CHANNEL_CAPACITY: usize = 1;
type RepaintCallback = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct RepaintSignal(Mutex<Option<RepaintCallback>>);

impl RepaintSignal {
    fn replace(&self, callback: RepaintCallback) {
        if let Ok(mut signal) = self.0.lock() {
            *signal = Some(callback);
        }
    }

    fn request(&self) {
        if let Ok(signal) = self.0.lock()
            && let Some(callback) = signal.as_ref()
        {
            callback();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioDropBounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioDropContent {
    pub origin_x: f32,
    pub origin_y: f32,
    pub width: f32,
    pub height: f32,
}

impl AudioDropBounds {
    fn contains(self, x: f32, y: f32) -> bool {
        self.left <= x && x < self.right && self.top <= y && y < self.bottom
    }

    fn is_valid(self) -> bool {
        self.left.is_finite()
            && self.top.is_finite()
            && self.right.is_finite()
            && self.bottom.is_finite()
            && self.left < self.right
            && self.top < self.bottom
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct HitTestState {
    bounds: Option<AudioDropBounds>,
    content: Option<AudioDropContent>,
    client_units_per_point_x: f32,
    client_units_per_point_y: f32,
    client_size: Option<(i32, i32)>,
    dpi: u32,
    drag_format_valid: bool,
}

impl HitTestState {
    fn allows_point(self, hwnd: HWND, point: &POINTL) -> bool {
        let Some(bounds) = self.bounds.filter(|bounds| bounds.is_valid()) else {
            return false;
        };
        let Some((width, height)) = self.client_size else {
            return false;
        };
        let Some(content) = self.content else {
            return false;
        };
        let Ok((current_width, current_height)) = client_size(hwnd) else {
            return false;
        };
        // SAFETY: this is the HWND supplied by the live eframe host.
        let current_dpi = unsafe { GetDpiForWindow(hwnd) };
        if (width, height) != (current_width, current_height)
            || self.dpi == 0
            || current_dpi != self.dpi
        {
            return false;
        }

        let mut client_point = POINT {
            x: point.x,
            y: point.y,
        };
        // SAFETY: `client_point` is writable and `hwnd` is the registered host window.
        if !unsafe { ScreenToClient(hwnd, &mut client_point).as_bool() } {
            return false;
        }
        let (x, y) = client_to_content(
            client_point.x,
            client_point.y,
            content,
            self.client_units_per_point_x,
            self.client_units_per_point_y,
        );
        bounds.contains(x, y)
    }
}

/// Owns OLE registration on the thread that owns the supplied window handle.
/// If registration fails, the regular file picker remains available.
pub struct AudioDropTarget {
    receiver: Receiver<PathBuf>,
    sender: SyncSender<PathBuf>,
    observed_hwnd: Option<HWND>,
    registered_hwnd: Option<HWND>,
    registered_target: Option<IDropTarget>,
    ole_initialized: bool,
    owner_thread: Option<ThreadId>,
    hit_test: Arc<Mutex<HitTestState>>,
    repaint_signal: Arc<RepaintSignal>,
    registration_error: Option<String>,
    _thread_bound: PhantomData<Rc<()>>,
}

impl AudioDropTarget {
    pub fn new() -> Self {
        let (sender, receiver) = sync_channel(DROP_CHANNEL_CAPACITY);
        Self {
            receiver,
            sender,
            observed_hwnd: None,
            registered_hwnd: None,
            registered_target: None,
            ole_initialized: false,
            owner_thread: None,
            hit_test: Arc::new(Mutex::new(HitTestState::default())),
            repaint_signal: Arc::new(RepaintSignal::default()),
            registration_error: None,
            _thread_bound: PhantomData,
        }
    }

    pub fn attach_window<H: HasWindowHandle + ?Sized>(&mut self, host: &H) -> Result<bool, String> {
        let hwnd = match host.window_handle().map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => HWND(handle.hwnd.get() as *mut _),
            Ok(_) => {
                self.detach_window();
                return Err("La fenêtre hôte n’expose pas un HWND Windows.".into());
            }
            Err(error) => {
                self.detach_window();
                return Err(format!("Accès à la fenêtre hôte impossible : {error}"));
            }
        };
        if hwnd.0.is_null() {
            self.detach_window();
            return Err("La fenêtre hôte ne fournit pas de HWND valide.".into());
        }
        if self.observed_hwnd == Some(hwnd) {
            return self
                .registered_hwnd
                .is_some_and(|registered| registered == hwnd)
                .then_some(())
                .ok_or_else(|| {
                    self.registration_error
                        .clone()
                        .unwrap_or_else(|| "Le dépôt de fichier OLE est indisponible.".into())
                })
                .map(|()| false);
        }

        self.detach_window();
        self.observed_hwnd = Some(hwnd);
        self.owner_thread = Some(std::thread::current().id());
        // SAFETY: registration and OLE initialization run on the eframe window's UI thread.
        if let Err(error) = unsafe { OleInitialize(None) } {
            self.registration_error = Some(format!("Initialisation OLE impossible : {error}"));
            return Err(self.registration_error.clone().unwrap_or_default());
        }
        self.ole_initialized = true;

        let target = DropTargetImpl {
            hwnd,
            hit_test: Arc::clone(&self.hit_test),
            sender: self.sender.clone(),
            repaint_signal: Arc::clone(&self.repaint_signal),
        }
        .into();
        // SAFETY: `hwnd` is the live host handle and `target` implements IDropTarget.
        if let Err(error) = unsafe { RegisterDragDrop(hwnd, &target) } {
            let message = format!("Enregistrement OLE impossible : {error}");
            self.detach_window();
            self.observed_hwnd = Some(hwnd);
            self.registration_error = Some(message.clone());
            return Err(message);
        }

        self.registered_hwnd = Some(hwnd);
        self.registered_target = Some(target);
        self.registration_error = None;
        Ok(true)
    }

    /// Updates the visible card and current egui-content-to-client mapping.
    pub fn set_visible_geometry(
        &mut self,
        bounds: Option<AudioDropBounds>,
        content: AudioDropContent,
    ) {
        let Some(hwnd) = self.registered_hwnd else {
            return;
        };
        let geometry = client_size(hwnd).ok().map(|client_size| {
            // SAFETY: `hwnd` is the HWND currently registered by this adapter.
            (client_size, unsafe { GetDpiForWindow(hwnd) })
        });
        if let Ok(mut state) = self.hit_test.lock() {
            let next_bounds = bounds.filter(|bounds| bounds.is_valid());
            let valid_content = content.origin_x.is_finite()
                && content.origin_y.is_finite()
                && content.width.is_finite()
                && content.height.is_finite()
                && content.width > 0.0
                && content.height > 0.0;
            let mapping = geometry.and_then(|((width, height), _)| {
                (valid_content && width > 0 && height > 0)
                    .then_some((width as f32 / content.width, height as f32 / content.height))
            });
            state.bounds = next_bounds;
            state.content = valid_content.then_some(content);
            if let Some((x, y)) = mapping {
                state.client_units_per_point_x = x;
                state.client_units_per_point_y = y;
            }
            state.client_size = geometry.map(|(size, _)| size);
            state.dpi = geometry.map_or(0, |(_, dpi)| dpi);
        }
    }

    pub fn set_repaint_callback<F>(&mut self, callback: F)
    where
        F: Fn() + Send + Sync + 'static,
    {
        self.repaint_signal.replace(Arc::new(callback));
    }

    pub fn detach(&mut self) {
        self.detach_window();
    }

    pub fn take_dropped_path(&mut self) -> Option<PathBuf> {
        match self.receiver.try_recv() {
            Ok(path) => Some(path),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => None,
        }
    }

    pub fn registration_error(&self) -> Option<&str> {
        self.registration_error.as_deref()
    }

    fn detach_window(&mut self) {
        if let Some(hwnd) = self.registered_hwnd.take() {
            // SAFETY: this HWND was registered by this object on its owner thread.
            let result = unsafe { RevokeDragDrop(hwnd) };
            if let Err(error) = result {
                eprintln!("RevokeDragDrop failed: {error}");
            }
        }
        self.registered_target = None;
        if self.ole_initialized {
            // SAFETY: balances the successful OleInitialize on the same UI thread.
            unsafe { OleUninitialize() };
            self.ole_initialized = false;
        }
        self.observed_hwnd = None;
        self.owner_thread = None;
        if let Ok(mut state) = self.hit_test.lock() {
            *state = HitTestState::default();
        }
    }
}

impl Default for AudioDropTarget {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AudioDropTarget {
    fn drop(&mut self) {
        debug_assert!(
            self.owner_thread
                .is_none_or(|owner| owner == std::thread::current().id()),
            "AudioDropTarget must be dropped on its window thread"
        );
        self.detach_window();
    }
}

#[implement(IDropTarget)]
struct DropTargetImpl {
    hwnd: HWND,
    hit_test: Arc<Mutex<HitTestState>>,
    sender: SyncSender<PathBuf>,
    repaint_signal: Arc<RepaintSignal>,
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for DropTargetImpl_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _key_state: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        // SAFETY: COM supplies a writable effect pointer or null; all uses below check null first.
        let Some(effect_mask) = unsafe { effect.as_ref() }.copied() else {
            return Ok(());
        };
        unsafe { effect.write(DROPEFFECT_NONE) };
        if let Ok(mut state) = self.hit_test.lock() {
            state.drag_format_valid = false;
        }
        let Some(data) = data.as_ref() else {
            return Ok(());
        };
        if single_audio_path(data).is_none() {
            return Ok(());
        }
        if effect_mask.0 & DROPEFFECT_COPY.0 == 0 {
            return Ok(());
        }
        if let Ok(mut state) = self.hit_test.lock() {
            state.drag_format_valid = true;
        }
        if !self.point_is_inside(point) {
            return Ok(());
        }
        unsafe { effect.write(DROPEFFECT_COPY) };
        Ok(())
    }

    fn DragOver(
        &self,
        _key_state: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        // SAFETY: COM supplies a writable effect pointer or null; all uses below check null first.
        let Some(effect_mask) = unsafe { effect.as_ref() }.copied() else {
            return Ok(());
        };
        unsafe { effect.write(DROPEFFECT_NONE) };
        let valid_format = self
            .hit_test
            .lock()
            .is_ok_and(|state| state.drag_format_valid);
        if effect_mask.0 & DROPEFFECT_COPY.0 != 0 && valid_format && self.point_is_inside(point) {
            unsafe { effect.write(DROPEFFECT_COPY) };
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        if let Ok(mut state) = self.hit_test.lock() {
            state.drag_format_valid = false;
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _key_state: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        // SAFETY: COM supplies a writable effect pointer or null; all uses below check null first.
        let Some(effect_mask) = unsafe { effect.as_ref() }.copied() else {
            return Ok(());
        };
        unsafe { effect.write(DROPEFFECT_NONE) };
        if let Ok(mut state) = self.hit_test.lock() {
            state.drag_format_valid = false;
        }
        if effect_mask.0 & DROPEFFECT_COPY.0 == 0 || !self.point_is_inside(point) {
            return Ok(());
        }
        let Some(data) = data.as_ref() else {
            return Ok(());
        };
        let Some(path) = single_audio_path(data) else {
            return Ok(());
        };
        if self.sender.try_send(path).is_ok() {
            unsafe { effect.write(DROPEFFECT_COPY) };
            self.repaint_signal.request();
        }
        Ok(())
    }
}

impl DropTargetImpl_Impl {
    fn point_is_inside(&self, point: &POINTL) -> bool {
        self.hit_test
            .lock()
            .is_ok_and(|state| state.allows_point(self.hwnd, point))
    }
}

fn single_audio_path(data: &IDataObject) -> Option<PathBuf> {
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: `format` is a fully initialized CF_HDROP request for the borrowed IDataObject.
    let medium = StorageMedium(unsafe { data.GetData(&format) }.ok()?);
    if medium.0.tymed != TYMED_HGLOBAL.0 as u32 {
        return None;
    }
    // SAFETY: `tymed` was checked as TYMED_HGLOBAL and the medium remains held by its guard.
    let hglobal = unsafe { medium.0.u.hGlobal };
    let drop_handle = HDROP(hglobal.0);
    // SAFETY: `drop_handle` wraps the CF_HDROP global handle held until this function returns.
    let count = unsafe { DragQueryFileW(drop_handle, u32::MAX, None) };
    if count != 1 {
        return None;
    }
    // SAFETY: index zero is valid because the preceding count is exactly one.
    let length = unsafe { DragQueryFileW(drop_handle, 0, None) } as usize;
    if length == 0 || length > 32_767 {
        return None;
    }
    let mut wide = vec![0u16; length + 1];
    // SAFETY: the output buffer fits the reported UTF-16 length plus its terminator.
    let written = unsafe { DragQueryFileW(drop_handle, 0, Some(&mut wide)) } as usize;
    if written != length {
        return None;
    }
    let path = PathBuf::from(OsString::from_wide(&wide[..written]));
    is_supported_audio_path(&path).then_some(path)
}

fn is_supported_audio_path(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("wav") || extension.eq_ignore_ascii_case("mp3")
    })
}

fn client_size(hwnd: HWND) -> windows::core::Result<(i32, i32)> {
    let mut rect = RECT::default();
    // SAFETY: `rect` is writable and `hwnd` is the registered host window.
    unsafe { GetClientRect(hwnd, &mut rect) }?;
    Ok((rect.right - rect.left, rect.bottom - rect.top))
}

fn client_to_content(
    client_x: i32,
    client_y: i32,
    content: AudioDropContent,
    units_per_point_x: f32,
    units_per_point_y: f32,
) -> (f32, f32) {
    (
        content.origin_x + client_x as f32 / units_per_point_x,
        content.origin_y + client_y as f32 / units_per_point_y,
    )
}

struct StorageMedium(STGMEDIUM);

impl Drop for StorageMedium {
    fn drop(&mut self) {
        // SAFETY: the medium was returned by the matching successful IDataObject::GetData call.
        unsafe { ReleaseStgMedium(&mut self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::{AudioDropBounds, AudioDropContent, client_to_content, is_supported_audio_path};

    #[test]
    fn drop_bounds_are_half_open_and_reject_invalid_geometry() {
        let bounds = AudioDropBounds {
            left: 10.0,
            top: 20.0,
            right: 50.0,
            bottom: 80.0,
        };
        assert!(bounds.contains(10.0, 20.0));
        assert!(bounds.contains(49.9, 79.9));
        assert!(!bounds.contains(50.0, 30.0));
        assert!(!bounds.contains(20.0, 80.0));
        assert!(
            !AudioDropBounds {
                right: 10.0,
                ..bounds
            }
            .is_valid()
        );
    }

    #[test]
    fn only_wav_and_mp3_extensions_are_accepted_case_insensitively() {
        assert!(is_supported_audio_path(std::path::Path::new("voice.WAV")));
        assert!(is_supported_audio_path(std::path::Path::new("voice.Mp3")));
        assert!(!is_supported_audio_path(std::path::Path::new("voice.txt")));
        assert!(!is_supported_audio_path(std::path::Path::new("voice")));
    }

    #[test]
    fn client_coordinates_map_from_content_origin_with_axis_specific_scale() {
        let logical = client_to_content(
            350,
            175,
            AudioDropContent {
                origin_x: 10.0,
                origin_y: 20.0,
                width: 500.0,
                height: 250.0,
            },
            1.4,
            0.7,
        );
        assert_eq!(logical, (260.0, 270.0));
    }
}
