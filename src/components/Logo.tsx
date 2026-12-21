// PalmSong's logo in the chosen colours, for the side bar.
import logo from "../../public/logo.svg?raw";

const drawing = logo.replaceAll("#ff3d7f", "var(--accent)").replaceAll("#120c0d", "var(--bg-solid)");

export const Logo = () => <div className="nav-logo" aria-hidden dangerouslySetInnerHTML={{ __html: drawing }} />;
