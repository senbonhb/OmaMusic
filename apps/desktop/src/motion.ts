import { useEffect, useState } from "react";

/** How long a closing panel stays for its exit animation; matches `theme.css`. */
const EXIT_MS = 180;

export const reducedMotion = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Keeps something mounted for a moment after `open` turns false, so it can animate out. */
export function usePresence(open: boolean) {
  const [mounted, setMounted] = useState(open);
  if (open && !mounted) setMounted(true);
  useEffect(() => {
    if (open) return;
    const timer = setTimeout(() => setMounted(false), reducedMotion() ? 0 : EXIT_MS);
    return () => clearTimeout(timer);
  }, [open]);
  return { mounted: open || mounted, closing: !open && mounted };
}
