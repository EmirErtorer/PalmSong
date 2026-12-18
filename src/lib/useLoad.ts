import { useEffect } from "react";

/** Loads something again when `deps` change, and drops failures and answers that come after the
 *  next change. `load` returns nothing when there's nothing to load. */
export function useLoad<T>(load: () => Promise<T> | null | undefined, got: (value: T) => void, deps: unknown[]) {
  useEffect(() => {
    let live = true;
    load()
      ?.then((v) => live && got(v))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, deps);
}
