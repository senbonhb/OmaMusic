import { useEffect, useState } from "react";

/** Destructive actions take a second click within three seconds. */
export function ConfirmButton({ label, onConfirm }: { label: string; onConfirm: () => void }) {
  const [armed, setArmed] = useState(false);
  useEffect(() => {
    if (!armed) return;
    const timer = setTimeout(() => setArmed(false), 3000);
    return () => clearTimeout(timer);
  }, [armed]);

  return (
    <button className={armed ? "danger" : ""} onClick={() => (armed ? onConfirm() : setArmed(true))}>
      {armed ? "Click again to confirm" : label}
    </button>
  );
}
