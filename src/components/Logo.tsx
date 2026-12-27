// PalmSong's logo in the colours around it, without its dark square.
import { useId } from "react";
import logo from "../../public/logo.svg?raw";

const COLOURS = { "#ff3d7f": "--accent", "#120c0d": "--bg-solid", "#ffb45e": "--logo-sun", "#19e6e0": "--logo-song" };
const drawing = Object.entries(COLOURS).reduce((d, [hex, name]) => d.replaceAll(hex, `var(${name})`), logo.replace(/<rect[^>]*>/, ""));

/** The names inside are its own, or a second logo on the page would take the first one's colours. */
export function Logo() {
  const id = useId().replace(/\W/g, "");
  const html = drawing.replace(/(id="|url\(#)(\w+)/g, `$1$2${id}`);
  return <span className="logo" aria-hidden dangerouslySetInnerHTML={{ __html: html }} />;
}
