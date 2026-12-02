"use client";

import { useEffect } from "react";
import Link from "next/link";
import { usePathname, useRouter } from "next/navigation";
import { ArrowLeft, Users, Video, ScrollText } from "lucide-react";
import { useProfile } from "@/hooks/useProfile";
import { cn } from "@/lib/utils";
import KiokuLogo from "@/components/brand/KiokuLogo";

// Route terpisah dari (main) — sesuai plan/admin-role-design.md ("bukan menempel
// ke dashboard biasa"). Guard di sini murni cek `role` dari GET /auth/me
// (plan/admin-role-frontend-handoff.md) — kalau bukan admin/superadmin, tendang
// balik ke /meetings. Default aman ke arah "bukan admin" kalau `role` belum ada
// sama sekali di response (mis. BE belum live).
export default function AdminLayout({ children }: { children: React.ReactNode }) {
    const router = useRouter();
    const pathname = usePathname();
    const { data: profile, isLoading } = useProfile();
    const isAdmin = !!profile?.role && profile.role !== "user";

    useEffect(() => {
        if (!isLoading && !isAdmin) {
            router.replace("/meetings");
        }
    }, [isLoading, isAdmin, router]);

    if (isLoading || !isAdmin) {
        return (
            <div className="w-full min-h-screen bg-ink-50 flex items-center justify-center text-ink-500 text-xs font-medium">
                Memeriksa akses...
            </div>
        );
    }

    const isActive = (href: string) => pathname.startsWith(href);

    return (
        <div className="w-full min-h-screen flex flex-col bg-ink-50">
            {/* Header disamain sama app/(main)/layout.tsx — logo indigo, nav underline
                brand pas aktif, bukan tema gelap terpisah — biar keliatan bagian dari
                app yang sama, bukan aplikasi lain. */}
            <header className="w-full border-b border-ink-200 bg-white sticky top-0 z-50">
                <div className="max-w-6xl mx-auto px-6 h-14 flex items-center justify-between gap-6">
                    <div className="flex items-center gap-6 min-w-0">
                        <div className="flex items-center gap-2.5 shrink-0">
                            <Link href="/" aria-label="Kioku — ke halaman utama">
                                <KiokuLogo />
                            </Link>
                            <span className="rounded-md bg-ink-100 px-2 py-0.5 text-[11px] font-semibold uppercase tracking-wider text-ink-600">
                                Admin
                            </span>
                        </div>

                        <nav className="hidden md:flex items-center gap-1 text-sm font-medium">
                            <Link
                                href="/admin/users"
                                className={cn(
                                    "flex items-center gap-2 px-3 py-1.5 rounded-lg transition-colors",
                                    isActive("/admin/users")
                                        ? "bg-brand-50 text-brand-900 font-semibold"
                                        : "text-ink-500 hover:text-ink-900 hover:bg-ink-100"
                                )}
                            >
                                <Users size={15} /> Pengguna
                            </Link>
                            <Link
                                href="/admin/meetings"
                                className={cn(
                                    "flex items-center gap-2 px-3 py-1.5 rounded-lg transition-colors",
                                    isActive("/admin/meetings")
                                        ? "bg-brand-50 text-brand-900 font-semibold"
                                        : "text-ink-500 hover:text-ink-900 hover:bg-ink-100"
                                )}
                            >
                                <Video size={15} /> Rapat
                            </Link>
                            <Link
                                href="/admin/audit-logs"
                                className={cn(
                                    "flex items-center gap-2 px-3 py-1.5 rounded-lg transition-colors",
                                    isActive("/admin/audit-logs")
                                        ? "bg-brand-50 text-brand-900 font-semibold"
                                        : "text-ink-500 hover:text-ink-900 hover:bg-ink-100"
                                )}
                            >
                                <ScrollText size={15} /> Audit Log
                            </Link>
                        </nav>
                    </div>

                    <div className="flex items-center gap-3 shrink-0">
                        <span className="hidden sm:inline text-[10px] font-bold uppercase tracking-wider bg-brand-50 text-brand-600 px-2.5 py-1 rounded-full">
                            {profile?.role}
                        </span>
                        <Link
                            href="/meetings"
                            className="flex items-center gap-1.5 text-xs font-semibold text-ink-500 hover:text-ink-900 transition"
                        >
                            <ArrowLeft size={14} /> Kembali ke App
                        </Link>
                    </div>
                </div>
            </header>

            <main className="w-full flex-1">{children}</main>
        </div>
    );
}
