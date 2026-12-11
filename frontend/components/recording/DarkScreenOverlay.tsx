"use client";

import React, { useEffect, useRef } from "react";

interface Props {
  elapsedLabel: string;
  onExit: () => void;
}

// Lapisan hitam penuh layar untuk menghemat baterai di HP (terutama layar OLED)
// tanpa mengunci layar — rekaman di browser berhenti kalau layar dikunci.
// Ini BUKAN penguncian: cukup ketuk di mana saja (atau Escape) untuk keluar.
export default function DarkScreenOverlay({ elapsedLabel, onExit }: Props) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    ref.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onExit();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onExit]);

  return (
    <div
      ref={ref}
      role="dialog"
      aria-modal="true"
      aria-label="Mode layar gelap, rekaman tetap berjalan. Ketuk untuk keluar."
      tabIndex={-1}
      onClick={onExit}
      className="fixed inset-0 z-[100] flex cursor-pointer select-none flex-col items-center justify-center bg-black outline-none"
    >
      <div className="flex items-center gap-2 text-sm font-medium text-seal-400/90">
        <span className="h-2.5 w-2.5 animate-pulse rounded-full bg-seal-500" aria-hidden="true" />
        Merekam
      </div>
      <p className="mt-4 font-mono text-6xl tabular-nums text-white/60 sm:text-7xl" role="timer">
        {elapsedLabel}
      </p>
      <p className="mt-8 text-xs text-white/30">Ketuk di mana saja untuk keluar · jangan kunci layar</p>
    </div>
  );
}
