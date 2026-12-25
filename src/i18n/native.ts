// The texts of the system's own menus: the menu-bar icon's and, on the Mac, the app's at the top of
// the screen. The app makes them in English (src-tauri/src/menus.rs) and gets the rest from here.
import { api } from "../lib/api";
import { tx, txc } from ".";

export const translateMenus = () =>
  api.menuTexts({
    "Open app": tx("Open app"),
    "Play / Pause": tx("Play / Pause"),
    "Small player": tx("Small player"),
    Quit: tx("Quit"),
    "About PalmSong": tx("About PalmSong"),
    Services: tx("Services"),
    "Hide PalmSong": tx("Hide PalmSong"),
    "Hide Others": tx("Hide Others"),
    "Quit PalmSong": tx("Quit PalmSong"),
    File: tx("File"),
    "Close Window": tx("Close Window"),
    Edit: txc("menu", "Edit"),
    Undo: tx("Undo"),
    Redo: tx("Redo"),
    Cut: tx("Cut"),
    Copy: tx("Copy"),
    Paste: tx("Paste"),
    "Select All": tx("Select All"),
    View: tx("View"),
    "Toggle Full Screen": tx("Toggle Full Screen"),
    Window: tx("Window"),
    Minimize: tx("Minimize"),
    Zoom: tx("Zoom"),
    Help: tx("Help"),
  });
