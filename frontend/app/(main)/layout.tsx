"use client";

import { useState, useRef, useEffect } from "react";
import { Video, CheckSquare, Calendar, User, LogOut, ShieldCheck } from "lucide-react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { logoutUser } from "@/lib/api";
import { cn } from "@/lib/utils";
import ReminderBell from "@/components/ReminderBell";
import ProfileSetupModal from "@/components/ProfileSetupModal";
import KiokuLogo from "@/components/brand/KiokuLogo";
import { useProfile } from "@/hooks/useProfile";

const PROFILE_SETUP_PROMPTED_KEY = "profile_setup_prompted";

export default function MainDashboardLayout({
    children,
}: {
    children: React.ReactNode;
}) {
    const [isOpen, setIsOpen] = useState(false);
    const dropdownRef = useRef<HTMLDivElement>(null);
    const pathname = usePathname();
    const isActive = (href: string) => pathname.startsWith(href);

    const [profileName, setProfileName] = useState("John Doe");

    // Popup lengkapi profil — muncul sekali (per browser, dilacak localStorage)
    // begitu data profil ASLI (dari GET /auth/me, bukan cache lokal fake session)
    // kedetek kosong semua. Ini kejadiannya paling sering pas abis login pertama
    // kali karena itu titik dimana user landing di halaman (main)/* pertama kali.
    const { data: profile } = useProfile();
    const [showProfileSetup, setShowProfileSetup] = useState(false);
    useEffect(() => {
        if (!profile) return;
        if (localStorage.getItem(PROFILE_SETUP_PROMPTED_KEY)) return;
        const isEmpty = !profile.job_title && !profile.department && !profile.bio;
        if (isEmpty) setShowProfileSetup(true);
    }, [profile]);
    const dismissProfileSetup = () => {
        localStorage.setItem(PROFILE_SETUP_PROMPTED_KEY, "true");
        setShowProfileSetup(false);
    };

    const loadProfileData = () => {
        const savedProfile = localStorage.getItem("user_profile");
        if (savedProfile) {
            try {
                const parsed = JSON.parse(savedProfile);
                if (parsed.name) setProfileName(parsed.name);
            } catch {
                localStorage.removeItem("user_profile");
            }
        }
    };

    const getInitials = (name: string) => {
        const parts = name.split(" ");
        if (parts.length >= 2) {
            return `${parts[0][0]}${parts[1][0]}`.toUpperCase();
        }
        return name.slice(0, 2).toUpperCase();
    };

    useEffect(() => {
        loadProfileData();
        window.addEventListener("profileUpdate", loadProfileData);
        const handleClickOutside = (event: MouseEvent) => {
            if (dropdownRef.current && !dropdownRef.current.contains(event.target as Node)) {
                setIsOpen(false);
            }
        };
        document.addEventListener("mousedown", handleClickOutside);
        return () => {
            document.removeEventListener("mousedown", handleClickOutside);
            window.removeEventListener("profileUpdate", loadProfileData);
        };
    }, []);

    return (
        <div className="w-full min-h-screen flex flex-col bg-ink-50 overflow-x-hidden">
            <header className="w-full border-b border-ink-200 bg-white sticky top-0 z-50">
                <div className="max-w-7xl mx-auto px-6 h-14 grid grid-cols-3 items-center">

                    {/* Logo */}
                    <Link href="/" className="flex items-center justify-start" aria-label="Kioku — ke halaman utama">
                        <KiokuLogo />
                    </Link>

                    {/* Navigasi */}
                    <nav className="hidden md:flex items-center justify-center gap-1 text-sm font-medium">
                        <Link
                            href="/meetings"
                            className={cn(
                                "flex items-center gap-2 px-3 py-1.5 rounded-lg transition-colors",
                                isActive("/meetings")
                                    ? "bg-brand-50 text-brand-900 font-semibold"
                                    : "text-ink-500 hover:text-ink-900 hover:bg-ink-100"
                            )}
                        >
                            <Video size={15} /> Rapat
                        </Link>
                        <Link
                            href="/calendar"
                            className={cn(
                                "flex items-center gap-2 px-3 py-1.5 rounded-lg transition-colors",
                                isActive("/calendar")
                                    ? "bg-brand-50 text-brand-900 font-semibold"
                                    : "text-ink-500 hover:text-ink-900 hover:bg-ink-100"
                            )}
                        >
                            <Calendar size={15} /> Kalender
                        </Link>
                        <Link
                            href="/action-items"
                            className={cn(
                                "flex items-center gap-2 px-3 py-1.5 rounded-lg transition-colors",
                                isActive("/action-items")
                                    ? "bg-brand-50 text-brand-900 font-semibold"
                                    : "text-ink-500 hover:text-ink-900 hover:bg-ink-100"
                            )}
                        >
                            <CheckSquare size={15} /> Tugas Saya
                        </Link>
                        {/* Sesuai plan/admin-role-frontend-handoff.md — cuma muncul kalau role !== "user" */}
                        {profile?.role && profile.role !== "user" && (
                            <Link
                                href="/admin"
                                className={cn(
                                    "flex items-center gap-2 px-3 py-1.5 rounded-lg transition-colors",
                                    isActive("/admin")
                                        ? "bg-brand-50 text-brand-900 font-semibold"
                                        : "text-ink-500 hover:text-ink-900 hover:bg-ink-100"
                                )}
                            >
                                <ShieldCheck size={15} /> Admin
                            </Link>
                        )}
                    </nav>

                    {/* Reminder Bell & Avatar */}
                    <div className="flex items-center justify-end gap-3 relative" ref={dropdownRef}>
                        <ReminderBell />
                        <button
                            onClick={() => setIsOpen(!isOpen)}
                            className="flex items-center gap-2.5 bg-ink-50 border border-ink-200 hover:border-brand-300 px-3 py-1.5 rounded-full transition-all cursor-pointer"
                        >
                            <div className="h-6 w-6 rounded-full bg-brand-600 text-[10px] font-bold flex items-center justify-center text-white">
                                {getInitials(profileName)}
                            </div>
                            <span className="text-xs font-semibold text-ink-700 hidden sm:inline">{profileName}</span>
                        </button>

                        {isOpen && (
                            <div className="absolute top-full right-0 mt-2 w-44 bg-white border border-ink-200 rounded-xl shadow-xl shadow-ink-200/60 overflow-hidden animate-in fade-in zoom-in duration-150">
                                <Link
                                    href="/profile"
                                    onClick={() => setIsOpen(false)}
                                    className="flex items-center gap-3 px-4 py-3 text-xs text-ink-600 hover:bg-ink-50 hover:text-ink-900 transition"
                                >
                                    <User size={14} /> Personal Info
                                </Link>
                                <div className="mx-3 border-t border-ink-100" />
                                <button
                                    onClick={() => logoutUser()}
                                    className="flex items-center gap-3 px-4 py-3 text-xs text-rose-500 hover:bg-rose-50 w-full transition"
                                >
                                    <LogOut size={14} /> Log Out
                                </button>
                            </div>
                        )}
                    </div>
                </div>
            </header>

            <main className="w-full flex-1">{children}</main>

            {showProfileSetup && <ProfileSetupModal onClose={dismissProfileSetup} />}
        </div>
    );
}
