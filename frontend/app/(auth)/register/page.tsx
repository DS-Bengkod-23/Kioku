"use client";

import React, { useState, useEffect, useRef } from "react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { Eye, EyeOff, ShieldCheck, User, Mail, Lock, Sparkles, MailCheck, ArrowLeft } from "lucide-react";
import KiokuLogo from "@/components/brand/KiokuLogo";
import { toast } from "sonner";
import { FormError } from "@/components/ui/form-error";
import { extractApiError } from "@/lib/utils";
import GoogleSignInButton from "@/components/auth/GoogleSignInButton";
import ResendVerificationButton from "@/components/auth/ResendVerificationButton";

export default function RegisterPage() {
  const router = useRouter();
  const [formData, setFormData] = useState({
    name: "",
    email: "",
    password: "",
    confirmPassword: ""
  });

  const [showPassword, setShowPassword] = useState(false);
  const [showConfirmPassword, setShowConfirmPassword] = useState(false);
  const [isLoading, setIsLoading] = useState(false);
  const [isFlying, setIsFlying] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  // Diisi email tujuan setelah register berhasil: akun belum bisa login sampai
  // tautan verifikasi di email diklik (issue #39), jadi tampilkan "Cek email Anda".
  const [sentTo, setSentTo] = useState<string | null>(null);

  const [passwordStrength, setPasswordStrength] = useState({ score: 0, label: "Belum Diisi", color: "bg-ink-200" });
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

  useEffect(() => {
    const pass = formData.password;
    if (!pass) {
      setPasswordStrength({ score: 0, label: "Belum Diisi", color: "bg-ink-200" });
      return;
    }
    let score = 0;
    if (pass.length >= 8) score += 2;
    if (/[0-9]/.test(pass)) score++;
    if (/[A-Z]/.test(pass)) score++;
    if (/[^A-Za-z0-9]/.test(pass)) score++;

    if (score <= 2) setPasswordStrength({ score: 1, label: "Weak", color: "bg-rose-500" });
    else if (score <= 4) setPasswordStrength({ score: 2, label: "Medium", color: "bg-amber-500" });
    else setPasswordStrength({ score: 3, label: "Strong", color: "bg-emerald-500" });
  }, [formData.password]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setFormError(null);

    if (formData.password.length < 8) {
      setFormError("Password minimal 8 karakter.");
      return;
    }
    if (formData.password !== formData.confirmPassword) {
      setFormError("Konfirmasi password tidak cocok!");
      return;
    }

    setIsLoading(true);

    try {
      await import("@/lib/api").then(m =>
        m.registerUser({ name: formData.name, email: formData.email, password: formData.password })
      );
      // 201 belum berarti bisa login: email verifikasi sudah otomatis terkirim.
      setSentTo(formData.email.trim());
      setIsLoading(false);
    } catch (err: unknown) {
      setFormError(extractApiError(err, "Pendaftaran gagal. Coba lagi."));
      setIsLoading(false);
    }
  };

  // Daftar & login dengan Google itu satu alur yang sama (backend find-or-create
  // user dari google_sub) — beda dari daftar password yang harus login manual
  // sesudahnya, di sini langsung dianggap sudah login begitu dapat JWT balik.
  const handleGoogleCredential = async (idToken: string) => {
    setIsLoading(true);
    setFormError(null);
    try {
      const data = await import("@/lib/api").then(m => m.loginWithGoogle(idToken));
      const userSession = {
        name: data.name || data.email.split("@")[0],
        email: data.email,
        role: "Team Member",
        department: "Product Development",
        joinDate: new Date().toLocaleDateString("id-ID", { month: "long", year: "numeric" }),
        bio: "",
      };
      localStorage.setItem("user_profile", JSON.stringify(userSession));
      window.dispatchEvent(new Event("profileUpdate"));

      toast.success("Berhasil daftar dengan Google!");
      const t1 = setTimeout(() => {
        setIsFlying(true);
        const t2 = setTimeout(() => router.replace("/meetings"), 1000);
        timeoutIds.current.push(t2);
      }, 600);
      timeoutIds.current.push(t1);
    } catch (err: unknown) {
      setFormError(extractApiError(err, "Daftar dengan Google gagal. Coba lagi."));
      setIsLoading(false);
    }
  };

  return (
    <div className="flex min-h-screen bg-ink-50 text-ink-900 font-sans overflow-hidden relative items-center justify-center">

      {/* MAIN CONTAINER */}
      <div className="w-full max-w-6xl mx-auto px-6 grid lg:grid-cols-12 gap-12 items-center relative z-10">

        {/* TATA LETAK KIRI: Branding & Copywriting */}
        <div className="hidden lg:flex lg:col-span-5 flex-col space-y-8 text-left">
          <KiokuLogo size="md" />

          <div className="space-y-4">
            <div className="inline-flex items-center gap-2 px-3 py-1 rounded-full border border-ink-200 bg-brand-50 text-xs text-brand-600 font-medium">
              <Sparkles size={12} /> Rapat tanpa ribet catat
            </div>
            <h1 className="text-4xl xl:text-5xl font-black tracking-tight leading-[1.15] text-ink-900">
              Mulai Sesi Rapat <br />
              <span className="text-brand-700">
                Pintar Anda.
              </span>
            </h1>
            <p className="text-sm text-ink-500 leading-relaxed max-w-sm">
              Gabung sekarang dan nikmati pencatatan berbasis AI otomatis, pembuatan poin tugas instan, dan kolaborasi cerdas.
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

        {/* TATA LETAK KANAN: Form Boks */}
        <div className="w-full lg:col-span-7 flex justify-center lg:justify-end">
          <div
            className={`w-full max-w-lg bg-white rounded-[32px] shadow-lg border border-ink-200 p-8 md:p-10
              transition-all duration-1000 ease-in-out transform relative overflow-hidden
              ${isFlying ? "opacity-0 -translate-y-[100vh] scale-75 rotate-6 blur-md" : "opacity-100 translate-y-0 scale-100"}`}
          >
            {sentTo ? (
              <div className="py-2" role="status" aria-live="polite">
                <div className="mb-6 h-14 w-14 rounded-2xl bg-brand-50 text-brand-700 flex items-center justify-center">
                  <MailCheck size={26} />
                </div>
                <h2 className="text-2xl font-extrabold tracking-tight text-ink-900">Cek email Anda</h2>
                <p className="mt-3 text-sm text-ink-600 leading-relaxed">
                  Kami mengirim tautan verifikasi ke <strong className="text-ink-900 break-words">{sentTo}</strong>.
                  Klik tautan itu untuk mengaktifkan akun, lalu login.
                </p>
                <p className="mt-2 text-xs text-ink-500">Tidak ada di kotak masuk? Cek juga folder spam.</p>

                <div className="mt-8 space-y-3">
                  <ResendVerificationButton email={sentTo} variant="primary" className="w-full py-3" />
                  <Link
                    href="/login"
                    className="flex w-full items-center justify-center rounded-xl border border-ink-300 py-3 text-xs font-semibold text-ink-700 transition hover:bg-ink-50"
                  >
                    Ke halaman login
                  </Link>
                </div>

                <button
                  type="button"
                  onClick={() => {
                    // Salah ketik email cukup didaftarkan ulang dengan alamat yang benar.
                    setSentTo(null);
                    setFormData((f) => ({ ...f, password: "", confirmPassword: "" }));
                  }}
                  className="mt-6 inline-flex items-center gap-1.5 text-xs font-semibold text-brand-600 hover:text-brand-700 hover:underline"
                >
                  <ArrowLeft size={14} /> Salah alamat? Ganti email
                </button>
              </div>
            ) : (
            <>
            <div className="mb-8">
              <h2 className="text-2xl font-extrabold tracking-wide text-ink-900">Daftar Akun Baru</h2>
              <p className="text-xs text-ink-500 mt-2 font-medium">Lengkapi data akun Kioku Anda</p>
            </div>

            <form onSubmit={handleSubmit} className="space-y-4">
              {/* FIELD NAMA */}
              <div className="space-y-2">
                <label className="block text-[11px] font-bold text-ink-500 uppercase tracking-widest">Nama Lengkap</label>
                <div className="relative">
                  <User size={16} className="absolute left-4 top-1/2 -translate-y-1/2 text-ink-400" />
                  <input
                    type="text"
                    name="name"
                    disabled={isLoading}
                    placeholder="John Doe"
                    value={formData.name}
                    onChange={handleChange}
                    className="w-full pl-11 pr-4 py-3 rounded-xl border border-ink-300 bg-white text-sm text-ink-900 focus:border-brand-500 focus:outline-none focus:ring-1 focus:ring-brand-500/20 transition-all placeholder-ink-400"
                    required
                  />
                </div>
              </div>

              {/* FIELD EMAIL */}
              <div className="space-y-2">
                <label className="block text-[11px] font-bold text-ink-500 uppercase tracking-widest">Email Address</label>
                <div className="relative">
                  <Mail size={16} className="absolute left-4 top-1/2 -translate-y-1/2 text-ink-400" />
                  <input
                    type="email"
                    name="email"
                    disabled={isLoading}
                    placeholder="name@example.com"
                    value={formData.email}
                    onChange={handleChange}
                    className="w-full pl-11 pr-4 py-3 rounded-xl border border-ink-300 bg-white text-sm text-ink-900 focus:border-brand-500 focus:outline-none focus:ring-1 focus:ring-brand-500/20 transition-all placeholder-ink-400"
                    required
                  />
                </div>
              </div>

              {/* FIELD PASSWORD */}
              <div className="space-y-2">
                <label className="block text-[11px] font-bold text-ink-500 uppercase tracking-widest">Password</label>
                <div className="relative">
                  <Lock size={16} className="absolute left-4 top-1/2 -translate-y-1/2 text-ink-400" />
                  <input
                    type={showPassword ? "text" : "password"}
                    name="password"
                    disabled={isLoading}
                    placeholder="••••••••"
                    value={formData.password}
                    onChange={handleChange}
                    className="w-full pl-11 pr-10 py-3 rounded-xl border border-ink-300 bg-white text-sm text-ink-900 focus:border-brand-500 focus:outline-none focus:ring-1 focus:ring-brand-500/20 transition-all placeholder-ink-400"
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

                {formData.password && (
                  <div className="pt-1 space-y-1.5 px-0.5">
                    <div className="flex justify-between items-center text-[10px] font-bold">
                      <span className="text-ink-500">Kekuatan Sandi:</span>
                      <span className={passwordStrength.score === 1 ? "text-rose-600" : passwordStrength.score === 2 ? "text-amber-700" : "text-emerald-700"}>
                        {passwordStrength.label}
                      </span>
                    </div>
                    <div className="h-[3px] w-full bg-ink-200 rounded-full overflow-hidden">
                      <div className={`h-full ${passwordStrength.color} transition-all duration-500`} style={{ width: passwordStrength.score === 1 ? "33%" : passwordStrength.score === 2 ? "66%" : "100%" }} />
                    </div>
                  </div>
                )}
              </div>

              {/* FIELD KONFIRMASI PASSWORD */}
              <div className="space-y-2">
                <label className="block text-[11px] font-bold text-ink-500 uppercase tracking-widest">Konfirmasi Password</label>
                <div className="relative">
                  <Lock size={16} className="absolute left-4 top-1/2 -translate-y-1/2 text-ink-400" />
                  <input
                    type={showConfirmPassword ? "text" : "password"}
                    name="confirmPassword"
                    disabled={isLoading}
                    placeholder="••••••••"
                    value={formData.confirmPassword}
                    onChange={handleChange}
                    className={`w-full pl-11 pr-10 py-3 rounded-xl border bg-white text-sm text-ink-900 focus:outline-none focus:ring-1 transition-all placeholder-ink-400 ${formData.confirmPassword && formData.password !== formData.confirmPassword
                      ? "border-rose-500/40 focus:border-rose-500 focus:ring-rose-500/20"
                      : "border-ink-300 focus:border-brand-500 focus:ring-brand-500/20"
                      }`}
                    required
                  />
                  <button
                    type="button"
                    onClick={() => setShowConfirmPassword(!showConfirmPassword)}
                    className="absolute right-3 top-1/2 -translate-y-1/2 text-ink-400 hover:text-ink-700 transition-colors"
                  >
                    {showConfirmPassword ? <EyeOff size={16} /> : <Eye size={16} />}
                  </button>
                </div>
                {formData.confirmPassword && formData.password !== formData.confirmPassword && (
                  <p className="text-[10px] text-rose-400 font-medium tracking-wide">Sandi tidak cocok!</p>
                )}
              </div>

              <FormError message={formError} />

              <button
                type="submit"
                disabled={isLoading}
                className="w-full py-3 mt-4 rounded-xl bg-brand-900 hover:bg-brand-800 text-white font-bold text-sm transition-all active:scale-[0.99] disabled:opacity-50"
              >
                {isLoading ? "Mendaftarkan..." : "Daftar Akun Baru"}
              </button>
            </form>

            <div className="flex items-center gap-3 my-6">
              <div className="h-px flex-1 bg-ink-200" />
              <span className="text-[10px] font-bold text-ink-400 uppercase tracking-widest">Atau</span>
              <div className="h-px flex-1 bg-ink-200" />
            </div>

            <GoogleSignInButton onCredential={handleGoogleCredential} text="signup_with" />

            <div className="text-center mt-6">
              <p className="text-xs text-ink-500 font-medium">
                Sudah memiliki akun?{" "}
                <Link href="/login" className="font-bold text-brand-600 hover:text-brand-700 hover:underline ml-0.5">
                  Masuk di sini
                </Link>
              </p>
            </div>
            </>
            )}
          </div>
        </div>

      </div>
    </div>
  );
}
