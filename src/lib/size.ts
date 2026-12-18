/** "174 MB", with a space that never breaks. */
export const size = (bytes: number) => (bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)}\u00a0GB` : `${Math.max(1, Math.round(bytes / 1e6))}\u00a0MB`);
