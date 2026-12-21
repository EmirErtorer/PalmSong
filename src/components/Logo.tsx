// PalmSong's logo in the colours around it, without its dark square.
import logo from "../../public/logo.svg?raw";

const drawing = logo.replaceAll("#ff3d7f", "var(--accent)").replaceAll("#120c0d", "var(--bg-solid)").replace(/<rect[^>]*>/, "");

export const Logo = () => <span className="logo" aria-hidden dangerouslySetInnerHTML={{ __html: drawing }} />;
