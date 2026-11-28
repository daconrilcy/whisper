use std::{
    ffi::{OsStr, OsString, c_void},
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr,
    sync::{Arc, Mutex, MutexGuard},
};

use eframe::egui::{self, Align, Layout, Rect, Vec2};
use windows::{
    Win32::{
        Foundation::{HGLOBAL, POINT, POINTL, RECT},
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
            Input::KeyboardAndMouse::GetActiveWindow,
            Shell::{DragQueryFileW, HDROP},
            WindowsAndMessaging::GetClientRect,
        },
    },
    core::{Ref, Result, implement},
};

#[derive(Clone, Copy)]
struct Geometry {
    card: Rect,
    content_origin: egui::Pos2,
    client_width: i32,
    client_height: i32,
    dpi: u32,
    client_units_per_point_x: f32,
    client_units_per_point_y: f32,
}

#[derive(Default)]
struct Observation {
    geometry: Option<Geometry>,
    egui_context: Option<egui::Context>,
    selected_path: Option<PathBuf>,
    accepted_drops: u32,
    rejected_drops: u32,
    last_event: String,
    hit_test_debug: String,
    registration: String,
}

type SharedObservation = Arc<Mutex<Observation>>;

#[implement(IDropTarget)]
struct ImportDropTarget {
    hwnd: usize,
    observation: SharedObservation,
}

impl IDropTarget_Impl for ImportDropTarget_Impl {
    fn DragEnter(
        &self,
        _data: Ref<IDataObject>,
        _key_state: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS,
        _point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // Offer COPY across this window only when the source permits it; `Drop`
        // classifies the eventual release as imported or rejected.
        set_effect(
            effect,
            if copy_is_offered(effect) {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            },
        );
        Ok(())
    }

    fn DragOver(
        &self,
        _key_state: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS,
        _point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // Preserve the source's effect mask during each OLE negotiation step.
        set_effect(
            effect,
            if copy_is_offered(effect) {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            },
        );
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _key_state: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let path = if copy_is_offered(effect) && self.hit_test(point) {
            data.as_ref().and_then(single_audio_path)
        } else {
            None
        };
        let (accepted, repaint) = {
            let mut observation = lock(&self.observation);
            if let Some(path) = path {
                observation.accepted_drops += 1;
                observation.selected_path = Some(path.clone());
                observation.last_event = format!("Accepted exactly one path: {}", path.display());
                (true, observation.egui_context.clone())
            } else {
                observation.rejected_drops += 1;
                observation.last_event =
                    "Rejected: outside Import card or not one WAV/MP3".to_owned();
                (false, observation.egui_context.clone())
            }
        };
        set_effect(
            effect,
            if accepted {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            },
        );
        if let Some(context) = repaint {
            context.request_repaint();
        }
        Ok(())
    }
}

impl ImportDropTarget {
    fn hit_test(&self, screen_point: &POINTL) -> bool {
        let hwnd = hwnd_from(self.hwnd);
        let mut observation = lock(&self.observation);
        let Some(geometry) = observation.geometry else {
            observation.hit_test_debug = format!(
                "Hit-test unavailable; screen=({}, {})",
                screen_point.x, screen_point.y
            );
            return false;
        };
        let Ok(current) = client_geometry(hwnd) else {
            observation.hit_test_debug = format!(
                "Hit-test unavailable (client metrics); screen=({}, {})",
                screen_point.x, screen_point.y
            );
            return false;
        };
        if current.0 != geometry.client_width
            || current.1 != geometry.client_height
            || current.2 != geometry.dpi
        {
            observation.hit_test_debug = format!(
                "Hit-test stale; screen=({}, {}), client={}×{} dpi={}, expected={}×{} dpi={}",
                screen_point.x,
                screen_point.y,
                current.0,
                current.1,
                current.2,
                geometry.client_width,
                geometry.client_height,
                geometry.dpi
            );
            return false;
        }
        let mut point = POINT {
            x: screen_point.x,
            y: screen_point.y,
        };
        // SAFETY: the OLE callback runs for this registered, live HWND and gives a screen-space point.
        if !unsafe { ScreenToClient(hwnd, &mut point) }.as_bool() {
            observation.hit_test_debug = format!(
                "ScreenToClient failed; screen=({}, {})",
                screen_point.x, screen_point.y
            );
            return false;
        }
        let logical = egui::pos2(
            geometry.content_origin.x + point.x as f32 / geometry.client_units_per_point_x,
            geometry.content_origin.y + point.y as f32 / geometry.client_units_per_point_y,
        );
        let inside = geometry.card.contains(logical);
        observation.hit_test_debug = format!(
            "screen=({}, {}) client=({}, {}) logical=({:.1}, {:.1}) scale=({:.2}, {:.2}) dpi={} card=({:.1},{:.1})–({:.1},{:.1}) hit={}",
            screen_point.x,
            screen_point.y,
            point.x,
            point.y,
            logical.x,
            logical.y,
            geometry.client_units_per_point_x,
            geometry.client_units_per_point_y,
            geometry.dpi,
            geometry.card.min.x,
            geometry.card.min.y,
            geometry.card.max.x,
            geometry.card.max.y,
            inside
        );
        inside
    }
}

struct MediumGuard(STGMEDIUM);

impl Drop for MediumGuard {
    fn drop(&mut self) {
        unsafe { ReleaseStgMedium(&mut self.0) };
    }
}

struct DropHarnessApp {
    observation: SharedObservation,
    target: Option<IDropTarget>,
    registered_hwnd: Option<usize>,
    ole_initialized: bool,
}

impl DropHarnessApp {
    fn new() -> Self {
        Self {
            observation: Arc::new(Mutex::new(Observation::default())),
            target: None,
            registered_hwnd: None,
            ole_initialized: false,
        }
    }

    fn ensure_registered(&mut self) {
        if self.target.is_some() {
            return;
        }
        // SAFETY: called from eframe's UI/event-loop thread; GetActiveWindow returns that thread's active window.
        let hwnd = unsafe { GetActiveWindow() };
        if hwnd.0.is_null() {
            lock(&self.observation).registration = "Waiting for eframe HWND".to_owned();
            return;
        }
        // SAFETY: COM/OLE initialization is performed once on the HWND's UI thread and balanced below.
        match unsafe { OleInitialize(None) } {
            Ok(()) => self.ole_initialized = true,
            Err(error) => {
                lock(&self.observation).registration = format!("OleInitialize failed: {error}");
                return;
            }
        }
        let target: IDropTarget = ImportDropTarget {
            hwnd: hwnd.0 as usize,
            observation: Arc::clone(&self.observation),
        }
        .into();
        // SAFETY: hwnd is a live eframe HWND, OLE is initialized on this thread, and target implements IDropTarget.
        match unsafe { RegisterDragDrop(hwnd, &target) } {
            Ok(()) => {
                self.registered_hwnd = Some(hwnd.0 as usize);
                self.target = Some(target);
                lock(&self.observation).registration =
                    format!("Registered on HWND 0x{:X}", hwnd.0 as usize);
                println!(
                    "RegisterDragDrop succeeded for HWND 0x{:X}",
                    hwnd.0 as usize
                );
            }
            Err(error) => {
                // SAFETY: balances the successful OleInitialize above after registration failed.
                unsafe { OleUninitialize() };
                self.ole_initialized = false;
                lock(&self.observation).registration = format!("RegisterDragDrop failed: {error}");
                eprintln!("RegisterDragDrop failed: {error}");
            }
        }
    }

    fn unregister(&mut self) {
        if let Some(hwnd) = self.registered_hwnd.take() {
            // SAFETY: this is the same HWND previously registered on the current UI thread.
            match unsafe { RevokeDragDrop(hwnd_from(hwnd)) } {
                Ok(()) => println!("RevokeDragDrop succeeded for HWND 0x{hwnd:X}"),
                Err(error) => eprintln!("RevokeDragDrop failed for HWND 0x{hwnd:X}: {error}"),
            }
            self.target.take();
        }
        if self.ole_initialized {
            // SAFETY: balances the successful OleInitialize call on this UI thread.
            unsafe { OleUninitialize() };
            self.ole_initialized = false;
            println!("OleUninitialize balanced");
        }
    }
}

impl eframe::App for DropHarnessApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let context = ui.ctx().clone();
        let close_requested = context.input(|input| input.viewport().close_requested());
        if close_requested {
            self.unregister();
        } else {
            self.ensure_registered();
        }
        let mut card_rect = None;
        let available = context.content_rect();
        ui.scope(|ui| {
            ui.heading("Whisper import drop target spike");
            ui.label("Drag the synthetic WAV onto the Import card. The right panel is outside.");
            ui.add_space(12.0);
            let row_height = (ui.available_height() - 8.0).max(220.0);
            let left_width = (ui.available_width() * 0.58).max(360.0);
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(left_width, row_height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        let response = egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.set_min_size(Vec2::new(left_width - 8.0, row_height - 8.0));
                            ui.heading("Import audio");
                            ui.label("Drop one WAV or MP3 here");
                            let observation = lock(&self.observation);
                            ui.label(format!("Accepted: {}", observation.accepted_drops));
                            ui.label(format!("Rejected: {}", observation.rejected_drops));
                            ui.separator();
                            ui.label(observation.registration.clone());
                            ui.label(observation.last_event.clone());
                            ui.label(observation.hit_test_debug.clone());
                            ui.separator();
                            if let Some(path) = &observation.selected_path {
                                ui.label(format!("Selected: {}", path.display()));
                            } else {
                                ui.label("Selected: (none)");
                            }
                        });
                        card_rect = Some(response.response.rect);
                    },
                );
                ui.add_space(8.0);
                ui.allocate_ui_with_layout(
                    Vec2::new((ui.available_width() - 8.0).max(220.0), row_height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.set_min_size(Vec2::new(200.0, row_height - 8.0));
                            ui.heading("Outside Import");
                            ui.label("Drop here must not select a path.");
                            ui.label(format!(
                                "Window content: {:.0} × {:.0}",
                                available.width(),
                                available.height()
                            ));
                            ui.label(format!(
                                "Pixels per point: {:.2}",
                                context.pixels_per_point()
                            ));
                        });
                    },
                );
            });
        });

        if let Some(card) = card_rect {
            let hwnd = self.registered_hwnd.map(hwnd_from);
            let metrics = hwnd.and_then(|hwnd| client_geometry(hwnd).ok());
            let mut observation = lock(&self.observation);
            observation.egui_context = Some(context.clone());
            observation.geometry = metrics.and_then(|(width, height, dpi)| {
                let logical_width = available.width();
                let logical_height = available.height();
                if logical_width <= 0.0 || logical_height <= 0.0 {
                    return None;
                }
                Some(Geometry {
                    card,
                    content_origin: available.min,
                    client_width: width,
                    client_height: height,
                    dpi,
                    client_units_per_point_x: width as f32 / logical_width,
                    client_units_per_point_y: height as f32 / logical_height,
                })
            });
        }
    }
}

impl Drop for DropHarnessApp {
    fn drop(&mut self) {
        self.unregister();
    }
}

fn client_geometry(hwnd: windows::Win32::Foundation::HWND) -> Result<(i32, i32, u32)> {
    let mut rect = RECT::default();
    // SAFETY: caller supplies the registered eframe HWND during its UI lifetime.
    unsafe { GetClientRect(hwnd, &mut rect)? };
    // SAFETY: same live HWND as the matching GetClientRect call.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    Ok((rect.right - rect.left, rect.bottom - rect.top, dpi))
}

fn single_audio_path(data: &IDataObject) -> Option<PathBuf> {
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: data is the borrowed IDataObject from the active OLE Drop callback.
    let medium = MediumGuard(unsafe { data.GetData(&format).ok()? });
    // SAFETY: GetData returned an STGMEDIUM for the requested CF_HDROP/HGLOBAL format.
    let handle: HGLOBAL = unsafe { medium.0.u.hGlobal };
    let drop_handle = HDROP(handle.0);
    // SAFETY: drop_handle is backed by the live STGMEDIUM, which remains held until this function returns.
    let count = unsafe { DragQueryFileW(drop_handle, u32::MAX, None) };
    if count != 1 {
        return None;
    }
    // SAFETY: same valid CF_HDROP and index zero, before the medium is released.
    let length = unsafe { DragQueryFileW(drop_handle, 0, None) } as usize;
    if length == 0 || length > 32_768 {
        return None;
    }
    let mut wide = vec![0_u16; length + 1];
    // SAFETY: the output slice is sized for the length reported immediately above plus its terminator.
    let copied = unsafe { DragQueryFileW(drop_handle, 0, Some(&mut wide)) } as usize;
    if copied != length {
        return None;
    }
    let path = PathBuf::from(OsString::from_wide(&wide[..copied]));
    let path = std::fs::canonicalize(path).ok()?;
    match path
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("wav" | "mp3") => Some(path),
        _ => None,
    }
}

fn hwnd_from(value: usize) -> windows::Win32::Foundation::HWND {
    windows::Win32::Foundation::HWND(value as *mut c_void)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn set_effect(target: *mut DROPEFFECT, value: DROPEFFECT) {
    if !target.is_null() {
        // SAFETY: OLE supplies a valid effect pointer for the duration of this callback; null is checked above.
        unsafe { target.write(value) };
    }
}

fn copy_is_offered(effect: *mut DROPEFFECT) -> bool {
    if effect.is_null() {
        return false;
    }
    // SAFETY: OLE supplies a valid effect pointer for the duration of this callback; null is checked above.
    unsafe { effect.read().contains(DROPEFFECT_COPY) }
}

fn main() -> eframe::Result {
    eframe::run_native(
        "Whisper UI drop harness",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1000.0, 640.0])
                .with_drag_and_drop(false),
            renderer: eframe::Renderer::Glow,
            ..Default::default()
        },
        Box::new(|_creation_context| Ok(Box::new(DropHarnessApp::new()))),
    )
}
