"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { ArrowRight, Menu, Video, X } from "lucide-react";
import { cn } from "@/lib/utils";

const NAV: [string, string][] = [
  ["#cerita", "Cerita"],
  ["#identitas", "Identitas"],
  ["#filosofi", "Filosofi"],
  ["#contoh", "Contoh Hasil"],
  ["#cara-kerja", "Di Balik Layar"],
  ["#batasan", "Batasan"],
  ["#roadmap", "Roadmap"],
];

export default function OverviewHeader() {
  const [open, setOpen] = useState(false);
  const [scrolled, setScrolled] = useState(false);

  // Header transparan di atas hero, jadi solid + berbayang setelah halaman di-scroll.
  useEffect(() => {
    const onScroll = () => setScrolled(window.scrollY > 8);
    onScroll();
    window.addEventListener("scroll", onScroll, { passive: true });
    return () => window.removeEventListener("scroll", onScroll);
  }, []);

  return (
    <header
      className={cn(
        "sticky top-0 z-50 transition-all duration-300",
        scrolled || open
          ? "bg-white/90 backdrop-blur-md border-b border-slate-200/80 shadow-sm"
          : "bg-transparent border-b border-transparent"
      )}
    >
      <div className="max-w-6xl mx-auto px-6 h-16 flex items-center justify-between gap-6">
        <Link href="/" className="flex items-center gap-2.5 shrink-0">
          <div className="h-8 w-8 rounded-lg bg-gradient-to-br from-indigo-500 to-violet-600 flex items-center justify-center shadow-lg shadow-indigo-500/25">
            <Video size={15} className="text-white" />
          </div>
          <span className="font-bold text-lg tracking-wide text-slate-900">Kioku</span>
          <span className="hidden sm:inline text-xs font-medium text-slate-400 border-l border-slate-200 pl-2.5 ml-0.5">
            Overview
          </span>
        </Link>

        <nav className="hidden xl:flex items-center gap-1 text-sm text-slate-500" aria-label="Bagian halaman">
          {NAV.map(([href, label]) => (
            <a key={href} href={href} className="px-3 py-2 rounded-lg hover:text-slate-900 hover:bg-slate-100/80 transition">
              {label}
            </a>
          ))}
        </nav>

        <div className="flex items-center gap-2">
          <Link
            href="/"
            className="hidden sm:inline-flex items-center gap-1.5 text-sm font-semibold bg-slate-900 hover:bg-slate-800 text-white px-4 py-2 rounded-lg transition"
          >
            Mulai pakai Kioku <ArrowRight size={14} />
          </Link>
          <button
            type="button"
            onClick={() => setOpen((v) => !v)}
            aria-label={open ? "Tutup menu" : "Buka menu"}
            aria-expanded={open}
            className="xl:hidden p-2 text-slate-500 hover:text-slate-900 transition"
          >
            {open ? <X size={20} /> : <Menu size={20} />}
          </button>
        </div>
      </div>

      {open && (
        <div className="xl:hidden border-t border-slate-100 bg-white">
          <div className="px-6 py-3">
            {NAV.map(([href, label]) => (
              <a
                key={href}
                href={href}
                onClick={() => setOpen(false)}
                className="block text-sm text-slate-600 hover:text-slate-900 py-2.5 border-b border-slate-50 last:border-0"
              >
                {label}
              </a>
            ))}
            <Link
              href="/"
              onClick={() => setOpen(false)}
              className="mt-3 mb-1 flex items-center justify-center gap-1.5 text-sm font-semibold bg-slate-900 text-white px-4 py-2.5 rounded-lg"
            >
              Mulai pakai Kioku <ArrowRight size={14} />
            </Link>
          </div>
        </div>
      )}
    </header>
  );
}
