"use client";

import React from "react";
import Link from "next/link";
import { ArrowLeft, Mail, ShieldCheck } from "lucide-react";
import KiokuLogo from "@/components/brand/KiokuLogo";

export default function ForgotPasswordPage() {
    return (
        <div className="flex min-h-screen bg-ink-50 text-ink-900 font-sans overflow-hidden relative items-center justify-center">

            {/* MAIN CONTAINER */}
            <div className="w-full max-w-6xl mx-auto px-6 grid lg:grid-cols-12 gap-12 items-center relative z-10">

                {/* TATA LETAK KIRI: Branding & Copywriting */}
                <div className="hidden lg:flex lg:col-span-5 flex-col space-y-8 text-left">
                    <KiokuLogo size="md" />

                    <div className="space-y-4">
                        <h1 className="text-4xl xl:text-5xl font-black tracking-tight leading-[1.15] text-ink-900">
                            Amankan Kembali <br />
                            <span className="text-brand-700">
                                Akun Anda.
                            </span>
                        </h1>
                        <p className="text-sm text-ink-500 leading-relaxed max-w-sm">
                            Pemulihan password mandiri belum tersedia saat ini. Hubungi admin untuk bantuan mengakses kembali akun Anda.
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

                {/* BAGIAN KANAN: Notice */}
                <div className="w-full lg:col-span-7 flex items-center justify-center p-6 lg:p-12 relative z-10">
                    <div className="w-full max-w-md bg-white rounded-3xl shadow-lg border border-ink-200 p-8 md:p-10 text-center">
                        <div className="mx-auto mb-6 h-14 w-14 rounded-full bg-brand-50 text-brand-700 flex items-center justify-center">
                            <Mail size={26} />
                        </div>

                        <h2 className="text-2xl font-bold text-ink-900 tracking-tight">Fitur Belum Tersedia</h2>
                        <p className="text-sm text-ink-500 mt-3 leading-relaxed">
                            Pemulihan password secara mandiri masih dalam pengembangan. Untuk saat ini, silakan hubungi
                            admin/organizer tim Anda untuk mendapatkan bantuan reset password.
                        </p>

                        <Link
                            href="/login"
                            className="mt-8 inline-flex items-center gap-2 justify-center w-full py-3.5 rounded-xl bg-brand-900 hover:bg-brand-800 text-white font-semibold text-sm transition-all active:scale-[0.98]"
                        >
                            <ArrowLeft size={16} /> Kembali ke Halaman Masuk
                        </Link>
                    </div>
                </div>
            </div>
        </div>
    );
}
