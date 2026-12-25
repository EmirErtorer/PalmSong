// The menu-bar panel: its language is loaded first, so every text is there when the page is read.
import { loadLanguage } from "./i18n";
import "./styles/index.css";

loadLanguage().then(() => import("./panel"));
