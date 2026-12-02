"use client";

import { useEffect, useRef, useState, type ReactNode } from "react";
import { cn } from "@/lib/utils";

interface Props {
  children: ReactNode;
  className?: string;
  // Jeda (detik) sebelum animasi mulai, untuk efek berurutan antar kartu.
  delay?: number;
}

// Konten muncul dengan animasi slide-up saat masuk layar — pola yang sama dengan
// useInView di landing page. Pengguna dengan "kurangi gerakan" langsung melihat
// kontennya tanpa animasi (lihat juga aturan prefers-reduced-motion di globals.css).
export default function Reveal({ children, className, delay = 0 }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [visible, setVisible] = useState(false);

  useEffect(() => {
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setVisible(true);
      return;
    }
    const el = ref.current;
    if (!el) return;
    const obs = new IntersectionObserver(
      ([entry]) => {
        if (entry.isIntersecting) {
          setVisible(true);
          obs.disconnect();
        }
      },
      { threshold: 0.12 }
    );
    obs.observe(el);
    return () => obs.disconnect();
  }, []);

  return (
    <div
      ref={ref}
      className={cn(visible ? "animate-slide-up" : "opacity-0", className)}
      style={delay ? { animationDelay: `${delay}s` } : undefined}
    >
      {children}
    </div>
  );
}
