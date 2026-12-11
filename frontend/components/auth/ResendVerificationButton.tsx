"use client";

import { useEffect, useState } from "react";
import { Loader2, Send } from "lucide-react";
import { toast } from "sonner";
import { resendEmailVerification } from "@/lib/api";
import { extractApiError, cn } from "@/lib/utils";

// Jeda setelah kirim ulang supaya pengguna tidak menabrak batas per menit di
// server (429). Server membatasi "per menit per IP" (sama seperti login), jadi
// jeda di sisi UI cukup satu menit; ini bukan batas server, hanya perilaku tombol.
const COOLDOWN_SECONDS = 60;

interface Props {
  email: string;
  label?: string;
  variant?: "primary" | "secondary";
  className?: string;
}

// Tombol "Kirim ulang tautan verifikasi" yang dipakai di layar "Cek email Anda"
// (register), pesan 403 di login, dan halaman /verify-email/[token] (issue #39).
export default function ResendVerificationButton({
  email,
  label = "Kirim ulang tautan",
  variant = "secondary",
  className,
}: Props) {
  const [isSending, setIsSending] = useState(false);
  const [cooldown, setCooldown] = useState(0);

  useEffect(() => {
    if (cooldown <= 0) return;
    const t = setTimeout(() => setCooldown((c) => c - 1), 1000);
    return () => clearTimeout(t);
  }, [cooldown]);

  const handleClick = async () => {
    const target = email.trim();
    if (!target) {
      toast.error("Isi alamat email terlebih dahulu.");
      return;
    }
    setIsSending(true);
    try {
      const res = await resendEmailVerification(target);
      // Server sengaja selalu menjawab sama (tidak membocorkan email terdaftar).
      toast.success(res.detail);
      setCooldown(COOLDOWN_SECONDS);
    } catch (err: unknown) {
      const res = (err as { response?: { status?: number; data?: { error?: string } } })?.response;
      if (res?.status === 429) {
        // Jawaban 429 memakai field `error`, bukan `detail`.
        toast.error(res.data?.error || "Terlalu sering. Tunggu sebentar lalu coba lagi.");
        setCooldown(COOLDOWN_SECONDS);
      } else {
        toast.error(extractApiError(err, "Gagal mengirim tautan. Coba lagi."));
      }
    } finally {
      setIsSending(false);
    }
  };

  const disabled = isSending || cooldown > 0;

  return (
    <button
      type="button"
      onClick={handleClick}
      disabled={disabled}
      className={cn(
        "inline-flex items-center justify-center gap-2 rounded-xl px-4 py-2.5 text-xs font-semibold transition disabled:cursor-not-allowed disabled:opacity-60",
        variant === "primary"
          ? "bg-brand-900 text-white hover:bg-brand-800"
          : "border border-ink-300 bg-white text-ink-700 hover:bg-ink-50",
        className
      )}
    >
      {isSending ? <Loader2 size={14} className="animate-spin" /> : <Send size={14} />}
      {isSending ? "Mengirim..." : cooldown > 0 ? `Kirim lagi dalam ${cooldown} dtk` : label}
    </button>
  );
}
