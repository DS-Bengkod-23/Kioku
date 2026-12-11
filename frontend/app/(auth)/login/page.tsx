"use client";

import React, { Suspense, useEffect, useRef, useState } from "react";
import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { Eye, EyeOff, Sparkles, ShieldCheck, MailWarning } from "lucide-react";
import KiokuLogo from "@/components/brand/KiokuLogo";
import { toast } from "sonner";
import { FormError } from "@/components/ui/form-error";
import { extractApiError, getApiErrorStatus } from "@/lib/utils";
import GoogleSignInButton from "@/components/auth/GoogleSignInButton";
import ResendVerificationButton from "@/components/auth/ResendVerificationButton";

// useSearchParams() wajib dibungkus <Suspense> di Next.js App Router (lihat juga
// fix yang sama di profile/page.tsx) — makanya default export cuma wrapper tipis.
export default function LoginPage() {
  return (
    <Suspense fallback={null}>
      <LoginPageInner />
    </Suspense>
  );
}

function LoginPageInner() {
  const router = useRouter();
  const searchParams = useSearchParams();

  // middleware.ts nyimpen tujuan asli user di ?redirect= sebelum nendang ke sini
  // (mis. buka /admin belum login -> /login?redirect=%2Fadmin). Validasi harus
  // path internal yang diawali "/" (bukan "//" yang browser anggap protocol-relative
  // ke domain lain) — jangan langsung percaya nilai query param mentah-mentah.
  const getRedirectTarget = () => {
    const redirect = searchParams.get("redirect");
    if (redirect && redirect.startsWith("/") && !redirect.startsWith("//")) {
      return redirect;
    }
    return "/meetings";
  };

  const [formData, setFormData] = useState({ email: "", password: "" });
  const [showPassword, setShowPassword] = useState(false);
  const [isLoading, setIsLoading] = useState(false);
  const [isFlying, setIsFlying] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  // Password benar tapi email belum diverifikasi -> server menjawab 403 (issue #39).
  const [unverified, setUnverified] = useState(false);
  const timeoutIds = useRef<ReturnType<typeof setTimeout>[]>([]);

  useEffect(() => {
    const timers = timeoutIds.current;
    return () => {
      timers.forEach(clearTimeout);
    };
  }, []);

  const handleChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    setFormData({ ...formData, [e.target.name]: e.target.value });
  };

  // Dipakai bareng oleh login password & login Google — satu-satunya beda antara
  // keduanya cuma dari mana `name`/`email` didapat (form vs response backend).
  const completeLogin = (name: string, email: string) => {
    const userSession = {
      name: name || email.split("@")[0],
      email,
      role: "Team Member",
      department: "Product Development",
      joinDate: new Date().toLocaleDateString("id-ID", { month: "long", year: "numeric" }),
      bio: "",
    };
    localStorage.setItem("user_profile", JSON.stringify(userSession));
    window.dispatchEvent(new Event("profileUpdate"));

    toast.success("Login berhasil! Menyiapkan dashboard Anda...");
    // ID timeout disimpan & dibersihkan saat unmount — tanpa ini, kalau user
    // pindah halaman (mis. klik "Daftar akun gratis") di antara submit dan
    // animasi selesai, router.replace tetap tereksekusi dan menyeret user
    // balik ke /meetings di tengah-tengah halaman lain.
    const t1 = setTimeout(() => {
      setIsFlying(true);
      const t2 = setTimeout(() => router.replace(getRedirectTarget()), 1000);
      timeoutIds.current.push(t2);
    }, 600);
    timeoutIds.current.push(t1);
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setIsLoading(true);
    setFormError(null);
    setUnverified(false);

    try {
      const data = await import("@/lib/api").then(m => m.loginUser(formData));
      completeLogin(data.name, formData.email);
    } catch (err: unknown) {
      if (getApiErrorStatus(err) === 403) {
        setUnverified(true);
      } else {
        setFormError(extractApiError(err, "Email atau password salah."));
      }
      setIsLoading(false);
    }
  };

  const handleGoogleCredential = async (idToken: string) => {
    setIsLoading(true);
    setFormError(null);
    try {
      const data = await import("@/lib/api").then(m => m.loginWithGoogle(idToken));
      completeLogin(data.name, data.email);
    } catch (err: unknown) {
      setFormError(extractApiError(err, "Login dengan Google gagal. Coba lagi."));
      setIsLoading(false);
    }
  };

  return (
    <div className="flex min-h-screen bg-ink-50 text-ink-900 font-sans overflow-hidden relative items-center justify-center">

      {/* MAIN CONTAINER */}
      <div className="w-full max-w-6xl mx-auto px-6 grid lg:grid-cols-12 gap-12 items-center relative z-10">

        {/* TATA LETAK KIRI: Branding & Copywriting (Komposisi 5 Kolom) */}
        <div className="hidden lg:flex lg:col-span-5 flex-col space-y-8 text-left">
          <KiokuLogo size="md" />

          <div className="space-y-4">
            <div className="inline-flex items-center gap-2 px-3 py-1 rounded-full border border-ink-200 bg-brand-50 text-xs text-brand-600 font-medium">
              <Sparkles size={12} /> Rapat tanpa ribet catat
            </div>
            <h1 className="text-4xl xl:text-5xl font-black tracking-tight leading-[1.15] text-ink-900">
              Selamat Datang <br />
              <span className="text-brand-700">
                Kembali.
              </span>
            </h1>
            <p className="text-sm text-ink-500 leading-relaxed max-w-sm">
              Masuk kembali untuk mengakses semua transkrip rapat otomatis, ringkasan berbasis AI, dan poin tugas penting Anda.
            </p>
          </div>

          <div className="pt-4">
            <div className="w-full max-w-[280px] p-4 rounded-2xl border border-ink-200 bg-white shadow-lg flex items-center gap-4">
              <div className="p-3 rounded-xl bg-brand-50 text-brand-700">
                <ShieldCheck size={24} />
              </div>
              <div>
                <h4 className="text-xs font-bold text-ink-900">Data di server sendiri</h4>
                <p className="text-[11px] text-ink-500 mt-0.5">Database & file rekaman tersimpan di server organisasimu</p>
              </div>
            </div>
          </div>
          <div className="text-[11px] text-ink-500">&copy; {new Date().getFullYear()} Kioku. All rights reserved.</div>
        </div>

        {/* BAGIAN KANAN: Form Wrapper */}
        <div className="w-full lg:col-span-7 flex items-center justify-center p-6 lg:p-12 relative z-10">
          <div
            className={`w-full max-w-md bg-white rounded-3xl shadow-lg border border-ink-200 p-8 md:p-10
            transition-all duration-1000 ease-in-out transform
            ${isFlying ? "opacity-0 -translate-y-[100vh] scale-75 rotate-12 blur-sm pointer-events-none" : "opacity-100 translate-y-0 scale-100"}`}
          >
            <div className="mb-8">
              <h2 className="text-2xl font-bold text-ink-900 tracking-tight">Masuk ke Akun Anda</h2>
              <p className="text-xs text-ink-500 mt-1.5">Silakan masukkan kredensial terdaftar untuk melanjutkan</p>
            </div>

            <form onSubmit={handleSubmit} className="space-y-5">
              <div className="space-y-2">
                <label className="block text-[11px] font-bold text-ink-500 uppercase tracking-widest">Email Address</label>
                <input
                  type="email"
                  name="email"
                  placeholder="name@example.com"
                  value={formData.email}
                  onChange={handleChange}
                  className="w-full px-4 py-3 rounded-xl border border-ink-300 bg-white text-sm text-ink-900 placeholder-ink-400 focus:border-brand-500 focus:outline-none transition-all focus:ring-1 focus:ring-brand-500/20"
                  required
                />
              </div>

              <div>
                <div className="flex justify-between items-center mb-2">
                  <label className="block text-[11px] font-bold text-ink-500 uppercase tracking-widest">Password</label>
                  <Link href="/forgot-password" className="text-[11px] font-semibold text-ink-500 hover:text-brand-600 hover:underline transition-colors">Lupa Password?</Link>
                </div>
                <div className="relative">
                  <input
                    type={showPassword ? "text" : "password"}
                    name="password"
                    placeholder="••••••••"
                    value={formData.password}
                    onChange={handleChange}
                    className="w-full px-4 py-3 pr-10 rounded-xl border border-ink-300 bg-white text-sm text-ink-900 placeholder-ink-400 focus:border-brand-500 focus:outline-none transition-all focus:ring-1 focus:ring-brand-500/20"
                    required
                  />
                  <button
                    type="button"
                    onClick={() => setShowPassword(!showPassword)}
                    className="absolute right-3 top-1/2 -translate-y-1/2 text-ink-400 hover:text-ink-700 transition-colors"
                  >
                    {showPassword ? <EyeOff size={16} /> : <Eye size={16} />}
                  </button>
                </div>
              </div>

              <FormError message={formError} />

              {unverified && (
                <div role="alert" className="rounded-xl border border-amber-200 bg-amber-50 p-4">
                  <div className="flex gap-3">
                    <MailWarning size={18} className="mt-0.5 shrink-0 text-amber-600" />
                    <div className="space-y-3">
                      <p className="text-xs leading-relaxed text-amber-900">
                        <strong>Email Anda belum diverifikasi.</strong> Cek kotak masuk (dan folder spam)
                        untuk tautan verifikasi dari Kioku.
                      </p>
                      <ResendVerificationButton email={formData.email} label="Kirim ulang tautan verifikasi" />
                    </div>
                  </div>
                </div>
              )}

              <button
                type="submit"
                disabled={isLoading}
                className="w-full py-3.5 mt-4 rounded-xl bg-brand-900 hover:bg-brand-800 text-white font-semibold text-sm transition-all active:scale-[0.98] disabled:opacity-50"
              >
                {isLoading ? "Memverifikasi..." : "Masuk Sekarang"}
              </button>
            </form>

            <div className="flex items-center gap-3 my-6">
              <div className="h-px flex-1 bg-ink-200" />
              <span className="text-[10px] font-bold text-ink-400 uppercase tracking-widest">Atau</span>
              <div className="h-px flex-1 bg-ink-200" />
            </div>

            <GoogleSignInButton onCredential={handleGoogleCredential} text="signin_with" />

            <div className="text-center mt-6">
              <p className="text-xs text-ink-500">
                Belum terdaftar?{" "}
                <Link href="/register" className="font-semibold text-brand-600 hover:text-brand-700 hover:underline transition-colors">Daftar akun gratis</Link>
              </p>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
