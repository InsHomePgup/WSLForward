use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, Rect, WindowEvent};

use crate::reconciler::AppState;

const MENU_OPEN: &str = "tray_open";
const MENU_PAUSE: &str = "tray_pause";
const MENU_EMERGENCY: &str = "tray_emergency";
const MENU_QUIT: &str = "tray_quit";

pub fn setup_tray(app: &AppHandle, state: Arc<AppState>) -> tauri::Result<()> {
    let open_item = MenuItem::with_id(app, MENU_OPEN, "打开主界面 / Open WSLForward", true, None::<&str>)?;
    let pause_item = MenuItem::with_id(app, MENU_PAUSE, "暂停 / 恢复自动转发", true, None::<&str>)?;
    let emergency_item = MenuItem::with_id(app, MENU_EMERGENCY, "一键急停 / 恢复对外暴露", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT, "彻底退出 / Quit", true, None::<&str>)?;

    let menu = Menu::with_items(app, &[&open_item, &pause_item, &emergency_item, &sep, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .tooltip("WSLForward")
        .show_menu_on_left_click(false)
        .on_menu_event({
            let state = state.clone();
            move |app, event| {
                let id = event.id().as_ref();
                match id {
                    MENU_OPEN => show_main_window(app),
                    MENU_PAUSE => {
                        let app_c = app.clone();
                        let st = state.clone();
                        tauri::async_runtime::spawn(async move {
                            {
                                let mut guard = st.policy_store.write().await;
                                guard.data.settings.auto_forward_paused =
                                    !guard.data.settings.auto_forward_paused;
                                let _ = guard.save_policies();
                            }
                            st.reconcile(&app_c, true).await;
                        });
                    }
                    MENU_EMERGENCY => {
                        let app_c = app.clone();
                        let st = state.clone();
                        tauri::async_runtime::spawn(async move {
                            let is_active = {
                                let guard = st.policy_store.read().await;
                                guard.data.settings.emergency_stop
                            };
                            if is_active {
                                {
                                    let mut guard = st.policy_store.write().await;
                                    guard.data.settings.emergency_stop = false;
                                    let _ = guard.save_policies();
                                }
                                st.reconcile(&app_c, true).await;
                            } else {
                                show_main_window(&app_c);
                                let _ = app_c.emit("confirm-emergency-stop", ());
                            }
                        });
                    }
                    MENU_QUIT => {
                        let app_c = app.clone();
                        let st = state.clone();
                        tauri::async_runtime::spawn(async move {
                            st.cleanup_on_exit().await;
                            app_c.exit(0);
                        });
                    }
                    _ => {}
                }
            }
        })
        .on_tray_icon_event(move |tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                position,
                rect,
                ..
            } = event
            {
                toggle_popover(tray.app_handle(), position, rect);
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}

pub fn sync_tray_visibility(app: &AppHandle, state: &Arc<AppState>, visible: bool) {
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_visible(visible);
        if !visible {
            if let Some(pop) = app.get_webview_window("tray-popover") {
                let _ = pop.hide();
            }
        }
    } else if visible {
        let _ = setup_tray(app, state.clone());
    }
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(pop) = app.get_webview_window("tray-popover") {
        let _ = pop.hide();
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

fn toggle_popover(app: &AppHandle, click_pos: PhysicalPosition<f64>, rect: Rect) {
    let pop = if let Some(existing) = app.get_webview_window("tray-popover") {
        existing
    } else {
        match tauri::WebviewWindowBuilder::new(
            app,
            "tray-popover",
            tauri::WebviewUrl::App("/?view=popover".into()),
        )
        .title("WSLForward Quick Panel")
        .inner_size(360.0, 480.0)
        .resizable(false)
        .decorations(false)
        .visible(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .build()
        {
            Ok(w) => w,
            Err(_) => {
                show_main_window(app);
                return;
            }
        }
    };

    if pop.is_visible().unwrap_or(false) {
        let _ = pop.hide();
        return;
    }

    let pop_size = pop.outer_size().unwrap_or(tauri::PhysicalSize {
        width: 360,
        height: 480,
    });

    let anchor_x = click_pos.x as i32;
    let anchor_y = match rect.position {
        tauri::Position::Physical(p) => p.y,
        tauri::Position::Logical(p) => p.y as i32,
    };

    let mut x = anchor_x - (pop_size.width as i32) / 2;
    let mut y = anchor_y - (pop_size.height as i32) - 8;

    if let Ok(Some(monitor)) = pop.current_monitor() {
        let mon_pos = monitor.position();
        let mon_size = monitor.size();
        let min_x = mon_pos.x + 8;
        let max_x = mon_pos.x + mon_size.width as i32 - pop_size.width as i32 - 8;
        let min_y = mon_pos.y + 8;
        let max_y = mon_pos.y + mon_size.height as i32 - pop_size.height as i32 - 8;
        x = x.clamp(min_x, max_x.max(min_x));
        if y < min_y {
            y = (click_pos.y as i32 + 12).clamp(min_y, max_y.max(min_y));
        } else {
            y = y.clamp(min_y, max_y.max(min_y));
        }
    }

    let _ = pop.set_position(PhysicalPosition::new(x.max(0), y.max(0)));
    let _ = pop.show();
    let _ = pop.set_focus();
}

pub fn handle_window_event(window: &tauri::Window, event: &WindowEvent, state: &Arc<AppState>) {
    let label = window.label();
    if label == "main" {
        if let WindowEvent::CloseRequested { api, .. } = event {
            if state.quitting.load(Ordering::SeqCst) {
                return;
            }
            let minimize_to_tray = state
                .policy_store
                .try_read()
                .map(|g| g.data.settings.close_behavior == crate::policy::CloseBehavior::MinimizeToTray)
                .unwrap_or(false);
            api.prevent_close();
            if minimize_to_tray {
                let _ = window.hide();
            } else {
                let _ = window.hide();
                let app_c = window.app_handle().clone();
                let st = state.clone();
                tauri::async_runtime::spawn(async move {
                    st.cleanup_on_exit().await;
                    app_c.exit(0);
                });
            }
        }
    } else if label == "tray-popover" {
        if let WindowEvent::Focused(false) = event {
            let _ = window.hide();
        }
    }
}
