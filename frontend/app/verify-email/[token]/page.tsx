"use client";

import React, { useEffect, useRef, useState } from "react";
import Link from "next/link";
import { useParams } from "next/navigation";
import { useQueryClient } from "@tanstack/react-query";
import { CheckCircle2, Loader2, MailX, Mail } from "lucide-react";
import KiokuLogo from "@/components/brand/KiokuLogo";
import ResendVerificationButton from "@/components/auth/ResendVerificationButton";
import { confirmEmailVerification, getProfile } from "@/lib/api";
import { extractApiError } from "@/lib/utils";

// Halaman publik (tanpa login) — tujuan tautan di email verifikasi (issue #39):
// verifikasi akun baru setelah register, atau konfirmasi ganti email di profil.
// Pola mirip /reset-password/[token].

type Status = "processing" | "success" | "error";

// Pesan server saat alamat tujuan ganti email keburu dipakai akun lain. Untuk
// kasus ini form kirim ulang tidak berguna; arahkan pilih email lain di profil.
const EMAIL_TAKEN = "Email sudah terdaftar";

export default function VerifyEmailPage() {
  const { token } = useParams<{ token: string }>();
  const queryClient = useQueryClient();
  const [status, setStatus] = useState<Status>("processing");
  const [message, setMessage] = useState("");
  const [isLoggedIn, setIsLoggedIn] = useState(false);
  const [resendEmail, setResendEmail] = useState("");
  // React Strict Mode di dev menjalankan effect dua kali. Server aman (klik kedua
  // tetap 200), tapi verifikasi cukup dijalankan sekali per halaman.
  const started = useRef(false);

  useEffect(() => {
    if (started.current) return;
    started.current = true;
    const loggedIn = !!localStorage.getItem("access_token");
    setIsLoggedIn(loggedIn);

    (async () => {
      try {
        const res = await confirmEmailVerification(token);
        setMessage(res.detail || "Email berhasil diverifikasi.");
        setStatus("success");

        // Kasus ganti email sambil login: tampilkan email baru di profil & header
        // tanpa perlu reload manual.
        if (loggedIn) {
          try {
            const profile = await getProfile();
            queryClient.setQueryData(["profile"], profile);
            localStorage.setItem("user_profile", JSON.stringify(profile));
            window.dispatchEvent(new Event("profileUpdate"));
          } catch {
            queryClient.invalidateQueries({ queryKey: ["profile"] });
          }
        }
      } catch (err) {
        setMessage(extractApiError(err, "Tautan verifikasi tidak valid atau sudah kedaluwarsa."));
        setStatus("error");
      }
    })();
  }, [token, queryClient]);

  const emailTaken = status === "error" && message === EMAIL_TAKEN;

  return (
    <div className="flex min-h-screen bg-ink-50 text-ink-900 font-sans items-center justify-center p-6">
      <div className="w-full max-w-md">
        <div className="mb-6 flex justify-center">
          <Link href="/" aria-label="Kioku — ke halaman utama">
            <KiokuLogo size="md" />
          </Link>
        </div>

        <div className="bg-white rounded-3xl shadow-lg border border-ink-200 p-8 md:p-10 text-center" aria-live="polite">
          {status === "processing" && (
            <div className="py-6">
              <Loader2 size={32} className="mx-auto animate-spin text-brand-600" />
              <h1 className="mt-5 text-xl font-bold tracking-tight">Memverifikasi email...</h1>
              <p className="mt-1.5 text-xs text-ink-500">Tunggu sebentar.</p>
            </div>
          )}

          {status === "success" && (
            <div className="py-2">
              <div className="mx-auto h-14 w-14 rounded-2xl bg-emerald-50 text-emerald-600 flex items-center justify-center">
                <CheckCircle2 size={28} />
              </div>
              <h1 className="mt-5 text-2xl font-bold tracking-tight">Email berhasil diverifikasi</h1>
              <p className="mt-2 text-sm text-ink-600">
                {isLoggedIn
                  ? "Alamat email baru sudah berlaku di akun Anda."
                  : "Akun Anda sudah aktif. Silakan login untuk mulai memakai Kioku."}
              </p>
              <Link
                href={isLoggedIn ? "/profile" : "/login"}
                className="mt-8 flex w-full items-center justify-center rounded-xl bg-brand-900 py-3.5 text-sm font-semibold text-white transition hover:bg-brand-800"
              >
                {isLoggedIn ? "Kembali ke profil" : "Login sekarang"}
              </Link>
            </div>
          )}

          {status === "error" && (
            <div className="py-2">
              <div className="mx-auto h-14 w-14 rounded-2xl bg-rose-50 text-rose-600 flex items-center justify-center">
                <MailX size={28} />
              </div>
              <h1 className="mt-5 text-2xl font-bold tracking-tight">Verifikasi gagal</h1>
              <p className="mt-2 text-sm text-ink-600">{message}</p>

              {emailTaken ? (
                <div className="mt-8 space-y-3 text-left">
                  <p className="rounded-xl bg-ink-100 p-4 text-xs leading-relaxed text-ink-600">
                    Alamat tujuan sudah dipakai akun lain. Pilih alamat email lain dari halaman profil.
                  </p>
                  <Link
                    href={isLoggedIn ? "/profile" : "/login"}
                    className="flex w-full items-center justify-center rounded-xl bg-brand-900 py-3 text-xs font-semibold text-white transition hover:bg-brand-800"
                  >
                    {isLoggedIn ? "Ke profil" : "Ke halaman login"}
                  </Link>
                </div>
              ) : (
                <div className="mt-8 text-left">
                  <label htmlFor="resend-email" className="block text-[11px] font-bold uppercase tracking-widest text-ink-500">
                    Kirim tautan baru ke
                  </label>
                  <div className="relative mt-2">
                    <Mail size={16} className="absolute left-4 top-1/2 -translate-y-1/2 text-ink-400" />
                    <input
                      id="resend-email"
                      type="email"
                      value={resendEmail}
                      onChange={(e) => setResendEmail(e.target.value)}
                      placeholder="name@example.com"
                      className="w-full rounded-xl border border-ink-300 bg-white py-3 pl-11 pr-4 text-sm text-ink-900 placeholder-ink-400 transition-all focus:border-brand-500 focus:outline-none focus:ring-1 focus:ring-brand-500/20"
                    />
                  </div>
                  <ResendVerificationButton email={resendEmail} label="Kirim tautan baru" variant="primary" className="mt-3 w-full py-3" />
                  <p className="mt-3 text-[11px] text-ink-500">
                    Untuk ganti email di profil, kirim ulang tautannya dari halaman profil.
                  </p>
                </div>
              )}
            </div>
          )}
        </div>

        {!isLoggedIn && (
          <div className="mt-6 text-center">
            <Link href="/login" className="text-xs text-ink-500 hover:text-brand-600 hover:underline transition-colors">
              Kembali ke halaman masuk
            </Link>
          </div>
        )}
      </div>
    </div>
  );
}
