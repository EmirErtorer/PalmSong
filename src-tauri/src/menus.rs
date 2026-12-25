//! The system's menus in the app's language. They're made in English; the page knows the language and
//! sends what each text says in it (src/i18n/native.ts).

use std::collections::HashMap;

use parking_lot::Mutex;
use tauri::menu::{Menu, MenuItemKind};
use tauri::{AppHandle, Manager, State, Wry};

/// The menus to translate, with the English text each item was made with.
#[derive(Default)]
pub struct Menus(Mutex<Vec<(MenuItemKind<Wry>, String)>>);

/// Remembers a menu's items, and those of the menus in it.
pub fn remember(app: &AppHandle, menu: &Menu<Wry>) {
    let mut found = Vec::new();
    collect(menu.items().unwrap_or_default(), &mut found);
    app.state::<Menus>().0.lock().extend(found);
}

fn collect(items: Vec<MenuItemKind<Wry>>, found: &mut Vec<(MenuItemKind<Wry>, String)>) {
    for item in items {
        let text = match &item {
            MenuItemKind::MenuItem(i) => i.text(),
            MenuItemKind::Submenu(i) => {
                collect(i.items().unwrap_or_default(), found);
                i.text()
            }
            MenuItemKind::Predefined(i) => i.text(),
            _ => continue,
        };
        if let Ok(text) = text {
            found.push((item, text.replace('&', "")));
        }
    }
}

/// What the page calls an item of the Mac's app menu.
fn name(text: &str) -> &str {
    match text {
        "About" => "About PalmSong",
        "Hide" => "Hide PalmSong",
        "Close" => "Close Window",
        _ => text,
    }
}

#[tauri::command]
pub fn menu_texts(menus: State<Menus>, texts: HashMap<String, String>) {
    for (item, english) in menus.0.lock().iter() {
        let Some(text) = texts.get(name(english)) else { continue };
        let _ = match item {
            MenuItemKind::MenuItem(i) => i.set_text(text),
            MenuItemKind::Submenu(i) => i.set_text(text),
            MenuItemKind::Predefined(i) => i.set_text(text),
            _ => Ok(()),
        };
    }
}
