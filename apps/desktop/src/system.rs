//! Tombol media keyboard dan system tray.
use global_hotkey::hotkey::{Code, HotKey};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use slint::ComponentHandle;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use ytm_ui::App;

#[derive(Clone, Copy)]
enum Action {
    Toggle,
    Next,
    Prev,
    Quit,
}

/// Harus tetap hidup; bila dibuang, tombol dan ikon ikut hilang.
pub struct System {
    _keys: Option<GlobalHotKeyManager>,
    _tray: Option<TrayIcon>,
}

pub fn install(app: &App) -> System {
    let weak = app.as_weak();
    let send = move |action| {
        // Gagal hanya bila jendela sudah ditutup.
        let _ = weak.upgrade_in_event_loop(move |app| match action {
            Action::Toggle => app.invoke_toggle(),
            Action::Next => app.invoke_next(false),
            Action::Prev => app.invoke_prev(),
            Action::Quit => {
                let _ = slint::quit_event_loop();
            }
        });
    };

    let keys = [
        (HotKey::new(None, Code::MediaPlayPause), Action::Toggle),
        (HotKey::new(None, Code::MediaTrackNext), Action::Next),
        (HotKey::new(None, Code::MediaTrackPrevious), Action::Prev),
    ];
    let manager = GlobalHotKeyManager::new().ok();
    if let Some(m) = &manager {
        for (key, _) in &keys {
            // Tombol yang sudah dipakai aplikasi lain dilewati.
            let _ = m.register(*key);
        }
    }
    let on_key = send.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state == HotKeyState::Pressed
            && let Some((_, action)) = keys.iter().find(|(k, _)| k.id() == e.id)
        {
            on_key(*action);
        }
    }));

    let items = [
        ("Putar / Jeda", Action::Toggle),
        ("Berikutnya", Action::Next),
        ("Sebelumnya", Action::Prev),
        ("Keluar", Action::Quit),
    ]
    .map(|(label, action)| (MenuItem::new(label, true, None), action));
    let menu = Menu::new();
    for (item, _) in &items {
        let _ = menu.append(item);
    }
    let ids = items.map(|(item, action)| (item.id().clone(), action));
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        if let Some((_, action)) = ids.iter().find(|(id, _)| *id == e.id) {
            send(*action);
        }
    }));

    let pixels = [220, 30, 50, 255].repeat(32 * 32);
    let tray = Icon::from_rgba(pixels, 32, 32).ok().and_then(|icon| {
        TrayIconBuilder::new()
            .with_tooltip("YTM Zero")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .build()
            .ok()
    });
    System { _keys: manager, _tray: tray }
}
