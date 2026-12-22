import { useState } from "react";
import { artUrl, type Track } from "../api";
import logo from "../logo.svg";

export function Cover({ track, eager }: { track: Track | null | undefined; eager?: boolean }) {
  const src = artUrl(track);
  // A missing or unreadable file falls back to the placeholder.
  const [broken, setBroken] = useState<string | null>(null);
  return src && src !== broken ? (
    <img className="cover" src={src} alt="" loading={eager ? "eager" : "lazy"} onError={() => setBroken(src)} />
  ) : (
    <div className="cover placeholder" aria-hidden="true">
      <img src={logo} alt="" />
    </div>
  );
}
