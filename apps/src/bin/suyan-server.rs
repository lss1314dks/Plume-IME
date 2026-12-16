#![windows_subsystem = "windows"]
#[cfg(not(any(feature = "native-popup", feature = "gpui-popup")))]
compile_error!("suyan-server requires either the `native-popup` or `gpui-popup` feature.");

use suyan::broker::Display;
use suyan::*;
use suyan_core::*;
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::CreateMutexW,
    },
    core::w,
};

// Elevated installers can start a process whose pipe cannot be opened by a
// normal editor. Refuse that instance before it takes the session mutex.
// A normal TSF host starts the server on demand when no instance exists.
fn elevated() -> windows::core::Result<bool> {
    use windows::Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{
            GetTokenInformation, TOKEN_ELEVATION_TYPE, TOKEN_QUERY, TokenElevationType,
            TokenElevationTypeFull,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let mut kind = TOKEN_ELEVATION_TYPE::default();
        let mut len = 0;
        let result = GetTokenInformation(
            token,
            TokenElevationType,
            Some(std::ptr::from_mut(&mut kind).cast()),
            std::mem::size_of_val(&kind) as u32,
            &mut len,
        );
        let _ = CloseHandle(token);
        result?;
        Ok(kind == TokenElevationTypeFull)
    }
}

#[cfg(all(feature = "native-popup", not(feature = "gpui-popup")))]
fn run_ui(rx: async_channel::Receiver<Display>) {
    let _ = suyan::popup::window::run(rx);
}

#[cfg(feature = "gpui-popup")]
fn run_ui(rx: async_channel::Receiver<Display>) {
    use gpui::{prelude::*, *};
    use suyan::broker::Display;
    use std::{
        cell::Cell,
        rc::Rc,
        time::{Duration, Instant},
    };

    struct Popup {
        f: Frame,
        emoji: Option<EmojiPanel>,
        // A new candidate list gets its own token. Old mouse handlers must never
        // select an index from a newer list while a redraw is pending.
        click_serial: Rc<Cell<u32>>,
        cfg: Settings,
        a: suyan_core::Anchor,
        layout: CandidateLayout,
        visible: bool,
        placed_area: Option<native::WorkArea>,
        placed_rect: Option<native::PlacedRect>,
    }
    impl Render for Popup {
        fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let a = self.a;
            if self.visible {
                perf::mark("render", self.f.serial);
            }
            let seq = self.click_serial.clone();
            let c = palette(w, &self.cfg);
            if std::env::var_os("SUYAN_DEBUG_WINDOW").is_some() {
                eprintln!("drawing {} {:?}", self.f.choices.len(), w.viewport_size());
            }
            if let Some(panel) = &self.emoji {
                let seq_pick = seq.clone();
                let seq_cmd = seq;
                emoji_panel(
                    panel,
                    c,
                    move |id, _, _| native::pick_emoji(a, id, seq_pick.get()),
                    move |cmd, _, _| native::emoji_cmd(a, cmd, seq_cmd.get()),
                )
            } else {
                candidates(
                    &self.f,
                    self.cfg.font as f32,
                    c,
                    &self.layout,
                    move |i, _, _| native::choose(a, i, seq.get()),
                )
            }
        }
    }

    gpui_platform::application().run(move |cx| {
        let opening = cx.open_window(
            WindowOptions {
                titlebar: None,
                kind: WindowKind::PopUp,
                // The editor owns focus. IPC updates don't count as GPUI input,
                // so the default inactive-window policy would cap us at 30 Hz.
                inactive_frame_interval: None,
                focus: false,
                show: false,
                is_resizable: false,
                is_minimizable: false,
                ..Default::default()
            },
            |w, cx| {
                native::init(native::handle(w));
                cx.new(|_| Popup {
                    f: Frame::default(),
                    emoji: None,
                    click_serial: Rc::default(),
                    cfg: Settings::default(),
                    a: suyan_core::Anchor::default(),
                    layout: CandidateLayout::default(),
                    visible: false,
                    placed_area: None,
                    placed_rect: None,
                })
            },
        );
        cx.spawn(async move |cx| {
            let Ok(window) = opening.await else {
                cx.update(|cx| cx.quit());
                return;
            };
            // Coalesce bursts faster than the active display refresh budget so resizes
            // never starve paint messages, while keeping 60-165+ Hz updates unthrottled.
            let mut min_interval = Duration::from_micros(4_500);
            let mut last_show: Option<Instant> = None;
            while let Ok(mut display) = rx.recv().await {
                if matches!(display, Display::Show(..))
                    && let Some(last) = last_show
                    && last.elapsed() < min_interval
                {
                    let wait_interval = min_interval;
                    cx.background_executor()
                        .spawn(async move {
                            let delay = wait_interval.saturating_sub(last.elapsed());
                            if !delay.is_zero() {
                                native::sleep_precise(delay);
                            }
                        })
                        .await;
                }
                while let Ok(next) = rx.try_recv() {
                    display = next;
                }
                last_show = matches!(display, Display::Show(..)).then(Instant::now);
                if matches!(display, Display::Quit) {
                    perf::flush();
                    cx.update(|cx| cx.quit());
                    break;
                }
                let change = cx.update(|cx| {
                    window.update(cx, |v, w, cx| {
                        let hwnd = native::handle(w);
                        match display {
                            Display::Show(f, emoji, cfg, a) => {
                                perf::mark("ui", f.serial);
                                let Some(area) = native::work_area(a) else {
                                    native::hide(hwnd);
                                    v.visible = false;
                                    v.placed_area = None;
                                    v.placed_rect = None;
                                    return None;
                                };
                                let interval = area.min_update_interval();
                                let is_emoji = emoji.is_some();
                                let (width, height, text_changed) = if is_emoji {
                                    (EMOJI_PANEL_WIDTH, EMOJI_PANEL_HEIGHT, v.emoji != emoji)
                                } else {
                                    let sz = cfg.font as f32;
                                    let text_changed = v.emoji.is_some()
                                        || v.f.choices != f.choices
                                        || v.cfg.font != cfg.font
                                        || v.placed_area != Some(area);
                                    if text_changed {
                                        v.layout = measure_candidates(w, &f, sz, area.logical());
                                    }
                                    (v.layout.width, v.layout.height, text_changed)
                                };
                                perf::mark("layout", f.serial);
                                let next_rect = native::compute_rect(a, area, width, height);
                                let prev_rect = if v.visible { v.placed_rect } else { None };
                                let place_needed = prev_rect != Some(next_rect);
                                let resized = prev_rect.is_none_or(|p| p.w != next_rect.w || p.h != next_rect.h);
                                let visual_changed = text_changed
                                    || !v.visible
                                    || v.emoji != emoji
                                    || v.f.selected != f.selected
                                    || v.cfg.theme != cfg.theme
                                    || v.a.sink != a.sink;
                                if visual_changed {
                                    v.click_serial = Rc::new(Cell::new(f.serial));
                                } else {
                                    v.click_serial.set(f.serial);
                                }
                                v.f = f;
                                v.emoji = emoji;
                                v.a = a;
                                v.cfg = cfg;
                                v.visible = true;
                                v.placed_area = Some(area);
                                v.placed_rect = Some(next_rect);
                                if place_needed {
                                    Some((hwnd, prev_rect, next_rect, visual_changed || resized, interval, v.f.serial))
                                } else {
                                    if visual_changed {
                                        perf::mark("refresh", v.f.serial);
                                        cx.notify();
                                        w.refresh();
                                    }
                                    Some((hwnd, None, next_rect, false, interval, 0))
                                }
                            }
                            _ => {
                                if v.visible {
                                    native::hide(hwnd);
                                    v.visible = false;
                                    v.placed_area = None;
                                    v.placed_rect = None;
                                }
                                v.emoji = None;
                                None
                            }
                        }
                    })
                });
                if let Ok(Some((h, prev_rect, next_rect, needs_draw, interval, serial))) = change {
                    min_interval = interval;
                    if serial != 0 {
                        perf::mark("place", serial);
                        let shown = native::place(h, prev_rect, next_rect);
                        if !shown || needs_draw {
                            let _ = cx.update(|cx| {
                                window.update(cx, |v, w, cx| {
                                    if shown {
                                        perf::mark("refresh", serial);
                                        cx.notify();
                                        w.refresh();
                                    } else {
                                        v.visible = false;
                                        v.placed_area = None;
                                        v.placed_rect = None;
                                    }
                                })
                            });
                        }
                    }
                }
            }
        })
        .detach();
    });
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--stop") {
        ipc::control(suyan_core::Action::Shutdown);
        return;
    }
    if elevated().unwrap_or(true) {
        return;
    }
    let Ok(_mutex) = (unsafe { CreateMutexW(None, false, w!("Local\\SuyanIME.Server.1")) }) else {
        return;
    };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return;
    }
    let (tx, rx) = async_channel::unbounded();
    let worker = std::thread::spawn(move || {
        if broker::start(tx.clone()).is_err() {
            let _ = tx.try_send(Display::Quit);
        }
    });
    run_ui(rx);
    let _ = ipc::control(suyan_core::Action::Shutdown);
    let _ = worker.join();
}
