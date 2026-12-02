"use client";

import { useState, useRef, useEffect } from "react";
import Link from "next/link";
import {
  ArrowRight, Menu, X, Mic2, Brain, ListChecks,
  Upload, Zap, Mail, Server, Users, FileText,
} from "lucide-react";
import { useAppConfig } from "@/hooks/useAppConfig";
import KiokuLogo from "@/components/brand/KiokuLogo";

// ── Scroll reveal ─────────────────────────────────────────────────────────────
function useInView(ref: React.RefObject<HTMLElement | null>, threshold = 0.12) {
  const [inView, setInView] = useState(false);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const obs = new IntersectionObserver(([e]) => { if (e.isIntersecting) setInView(true); }, { threshold });
    obs.observe(el);
    return () => obs.disconnect();
  }, [ref, threshold]);
  return inView;
}

// ── SVG Avatar ────────────────────────────────────────────────────────────────
const AVATAR_GRADIENTS: [string, string][] = [
  ["#4B6993", "#3D5A80"],
  ["#4B6993", "#6886AE"],
  ["#06b6d4", "#4B6993"],
  ["#10b981", "#059669"],
  ["#f59e0b", "#d97706"],
  ["#ec4899", "#db2777"],
];

function Avatar({ name, colorIdx = 0, size = 36 }: { name: string; colorIdx?: number; size?: number }) {
  const [from, to] = AVATAR_GRADIENTS[colorIdx % AVATAR_GRADIENTS.length];
  const initials = name.split(" ").slice(0, 2).map((w) => w[0]).join("").toUpperCase();
  const gid = `ag-${name.replace(/\s+/g, "-").toLowerCase()}`;
  return (
    <svg width={size} height={size} viewBox="0 0 36 36" fill="none">
      <defs>
        <linearGradient id={gid} x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stopColor={from} />
          <stop offset="100%" stopColor={to} />
        </linearGradient>
      </defs>
      <circle cx="18" cy="18" r="18" fill={`url(#${gid})`} />
      <text x="18" y="23" textAnchor="middle" fill="white" fontSize="12" fontWeight="bold" fontFamily="system-ui,sans-serif">{initials}</text>
    </svg>
  );
}

// ── Waveform ──────────────────────────────────────────────────────────────────
const WAVE_HEIGHTS = [8, 18, 28, 20, 32, 24, 14, 28, 36, 22, 16, 30, 26, 18, 34, 20, 28, 12, 24, 32, 18, 26, 22, 16];
const WAVE_COLORS  = ["bg-brand-400", "bg-brand-400", "bg-brand-300", "bg-brand-400"];

// ── Marquee items ─────────────────────────────────────────────────────────────
const MARQUEE = [
  { icon: Mic2, text: "Transkripsi Otomatis" },
  { icon: Brain, text: "Ringkasan AI" },
  { icon: ListChecks, text: "Action Items" },
  { icon: Mail, text: "Email Otomatis" },
  { icon: Server, text: "Self-hosted" },
  { icon: Users, text: "Label Pembicara" },
  { icon: FileText, text: "Notulen PDF" },
  { icon: Zap, text: "Proses Otomatis" },
];

// ── Feature SVG illustrations ─────────────────────────────────────────────────
const TranscriptSVG = () => (
  <svg viewBox="0 0 340 220" fill="none" xmlns="http://www.w3.org/2000/svg" className="w-full h-full">
    <rect width="340" height="220" rx="16" fill="#FAF8F4" />
    {[12,20,35,28,45,55,40,30,50,60,42,25,38,52,44,30,20,45,60,48,35,25,40,50,38].map((h, i) => (
      <rect key={i} x={20 + i * 12} y={80 - h / 2} width="7" height={h} rx="3"
        fill={i % 3 === 0 ? "#6886AE" : i % 3 === 1 ? "#91A9C9" : "#BACAE0"} opacity="0.85" />
    ))}
    <rect x="20" y="115" width="55" height="14" rx="4" fill="#DCE4EF" />
    <text x="47" y="126" textAnchor="middle" fontSize="8" fill="#3D5A80" fontWeight="bold">Audi</text>
    <rect x="100" y="115" width="60" height="14" rx="4" fill="#e0f2fe" />
    <text x="130" y="126" textAnchor="middle" fontSize="8" fill="#0369a1" fontWeight="bold">Helena</text>
    <rect x="185" y="115" width="55" height="14" rx="4" fill="#f0fdf4" />
    <text x="212" y="126" textAnchor="middle" fontSize="8" fill="#15803d" fontWeight="bold">Azmi</text>
    <rect x="20" y="142" width="240" height="7" rx="3" fill="#E4DED3" />
    <rect x="20" y="155" width="180" height="7" rx="3" fill="#E4DED3" />
    <rect x="20" y="168" width="210" height="7" rx="3" fill="#E4DED3" />
    <rect x="20" y="181" width="155" height="7" rx="3" fill="#E4DED3" />
    <rect x="20" y="168" width="80" height="7" rx="3" fill="#BACAE0" />
    <circle cx="300" cy="55" r="30" fill="#DCE4EF" />
    <rect x="291" y="38" width="18" height="26" rx="9" fill="#4B6993" />
    <path d="M283 58c0 9.4 7.6 17 17 17s17-7.6 17-17" stroke="#4B6993" strokeWidth="2.5" strokeLinecap="round" fill="none" />
    <line x1="300" y1="75" x2="300" y2="82" stroke="#4B6993" strokeWidth="2.5" strokeLinecap="round" />
  </svg>
);

const BrainSVG = () => (
  <svg viewBox="0 0 340 220" fill="none" xmlns="http://www.w3.org/2000/svg" className="w-full h-full">
    <rect width="340" height="220" rx="16" fill="#FAF8F4" />
    <circle cx="170" cy="100" r="28" fill="#DCE4EF" stroke="#91A9C9" strokeWidth="2" />
    <text x="170" y="105" textAnchor="middle" fontSize="10" fill="#3D5A80" fontWeight="bold">AI</text>
    {[
      { cx: 75,  cy: 55,  label: "Transkrip",  bg: "#dbeafe", stroke: "#93c5fd" },
      { cx: 265, cy: 55,  label: "Keputusan",  bg: "#d1fae5", stroke: "#6ee7b7" },
      { cx: 55,  cy: 160, label: "Topik",      bg: "#fef3c7", stroke: "#fcd34d" },
      { cx: 285, cy: 160, label: "Action",     bg: "#fce7f3", stroke: "#f9a8d4" },
    ].map((n, i) => (
      <g key={i}>
        <line x1="170" y1="100" x2={n.cx} y2={n.cy} stroke="#BACAE0" strokeWidth="1.5" strokeDasharray="4 3" opacity="0.7" />
        <circle cx={n.cx} cy={n.cy} r="23" fill={n.bg} stroke={n.stroke} strokeWidth="1.5" />
        <text x={n.cx} y={n.cy + 4} textAnchor="middle" fontSize="7" fill="#5A5853" fontWeight="600">{n.label}</text>
      </g>
    ))}
    <rect x="95" y="170" width="150" height="36" rx="8" fill="white" stroke="#E4DED3" strokeWidth="1" />
    <rect x="105" y="180" width="90" height="5" rx="2" fill="#E4DED3" />
    <rect x="105" y="190" width="70" height="5" rx="2" fill="#E4DED3" />
    <rect x="105" y="200" width="80" height="5" rx="2" fill="#BACAE0" />
  </svg>
);

const ChecklistSVG = () => (
  <svg viewBox="0 0 340 220" fill="none" xmlns="http://www.w3.org/2000/svg" className="w-full h-full">
    <rect width="340" height="220" rx="16" fill="#FAF8F4" />
    {[
      { task: "Deploy staging environment", assignee: "HN", done: true,  due: "Besok",      c: "#4B6993" },
      { task: "Review sprint backlog",       assignee: "AU", done: true,  due: "Lusa",       c: "#4B6993" },
      { task: "Fine-tuning model v2",        assignee: "AZ", done: false, due: "Jum'at",     c: "#6886AE" },
      { task: "Write API documentation",     assignee: "AU", done: false, due: "Minggu ini", c: "#3D5A80" },
    ].map((item, i) => (
      <g key={i}>
        <rect x="20" y={25 + i * 44} width="300" height="36" rx="8"
          fill={item.done ? "#f0fdf4" : "white"} stroke={item.done ? "#bbf7d0" : "#E4DED3"} strokeWidth="1" />
        <circle cx="44" cy={43 + i * 44} r="9" fill={item.done ? "#22c55e" : "white"}
          stroke={item.done ? "#22c55e" : "#CDC6B9"} strokeWidth="1.5" />
        {item.done && <path d={`M38 ${43 + i * 44}l4.5 4.5 7-7`} stroke="white" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />}
        <text x="62" y={42 + i * 44} fontSize="9" fill={item.done ? "#86efac" : "#45464A"} fontWeight="500"
          textDecoration={item.done ? "line-through" : "none"}>{item.task}</text>
        <text x="62" y={53 + i * 44} fontSize="8" fill="#A19B91">{item.due}</text>
        <circle cx="292" cy={43 + i * 44} r="11" fill={item.c} opacity="0.9" />
        <text x="292" y={47 + i * 44} textAnchor="middle" fontSize="7" fill="white" fontWeight="bold">{item.assignee}</text>
      </g>
    ))}
    <rect x="20" y="203" width="300" height="6" rx="3" fill="#E4DED3" />
    <rect x="20" y="203" width="150" height="6" rx="3" fill="#22c55e" />
  </svg>
);

// ─────────────────────────────────────────────────────────────────────────────

export default function LandingPage() {
  const [activeFaq, setActiveFaq] = useState<number | null>(null);
  const [menuOpen, setMenuOpen]   = useState(false);

  // User yang sudah login tetap boleh melihat landing page (lihat middleware.ts);
  // tombol Masuk/Daftar diganti "Buka Dashboard". Dibaca di klien setelah mount —
  // token disimpan di localStorage (sama seperti lib/api.ts), tidak ada saat SSR.
  const [isLoggedIn, setIsLoggedIn] = useState(false);
  useEffect(() => {
    setIsLoggedIn(!!localStorage.getItem("access_token"));
  }, []);
  const primaryHref  = isLoggedIn ? "/meetings" : "/register";

  // Batas & format upload dari .env lewat GET /config — tidak ditulis ulang di sini.
  // Selama belum termuat, teksnya dibuat umum (tanpa angka).
  const { data: config } = useAppConfig();
  const formatsLabel = config?.allowed_audio_formats?.length
    ? config.allowed_audio_formats.map((f) => f.toUpperCase()).join(", ")
    : null;
  const maxSizeLabel = config ? `${config.max_upload_size_mb}MB` : null;

  const featuresRef = useRef<HTMLElement>(null);
  const stepsRef    = useRef<HTMLElement>(null);
  const testiRef    = useRef<HTMLElement>(null);
  const metricsRef  = useRef<HTMLElement>(null);

  const featuresVisible = useInView(featuresRef);
  const stepsVisible    = useInView(stepsRef);
  const testiVisible    = useInView(testiRef);
  const metricsVisible  = useInView(metricsRef);

  const faqs = [
    {
      question: "Format file apa saja yang didukung oleh Kioku?",
      answer: formatsLabel && maxSizeLabel
        ? `Kioku mendukung format ${formatsLabel} dengan ukuran maksimal ${maxSizeLabel} per unggahan.`
        : "Kioku mendukung format audio dan video populer. Batas ukuran per unggahan mengikuti pengaturan server Kioku kamu.",
    },
    {
      question: "Berapa lama waktu yang dibutuhkan AI untuk memproses rapat?",
      answer: "Rata-rata 15–20% dari durasi rekaman. Rapat 1 jam akan selesai diproses dalam 8–12 menit.",
    },
    {
      question: "Apakah Kioku bisa membedakan suara antar pembicara yang berbeda?",
      answer: "Ya, benar! Kioku dilengkapi dengan fitur Speaker Diarization yang otomatis mendeteksi dan memisahkan transkripsi berdasarkan siapa yang sedang berbicara dalam rapat.",
    },
    {
      question: "Apakah Kioku bisa mendeteksi bahasa campuran (Indonesia + Inggris)?",
      answer: "Ya. Model AI yang dipakai (Gemini atau OpenAI, sesuai pengaturan server) bisa menangani percakapan bahasa Indonesia yang bercampur istilah bahasa Inggris.",
    },
    {
      question: "Format notulensi apa saja yang dihasilkan oleh Kioku?",
      answer: "Kioku tidak hanya memberikan transkrip penuh, tetapi juga otomatis menyusun ringkasan rapat (summary), poin-poin keputusan penting, serta daftar tugas (action items) yang harus ditindaklanjuti.",
    },
    {
      question: "Apakah ada batasan durasi untuk rekaman rapat yang diunggah?",
      answer: "Ada. Untuk menjaga performa dan biaya pemrosesan AI, setiap server Kioku menetapkan batas durasi per rekaman. Batasnya diatur oleh pengelola server kamu.",
    },
    {
      question: "Apakah data rapat dikirim ke luar server?",
      answer: "Sebagian, ya. Aplikasi, database, file rekaman, dan email berjalan di server kamu sendiri. Tapi untuk transkripsi dan ringkasan, audio dan teks transkrip dikirim ke penyedia AI (Gemini atau OpenAI, sesuai pengaturan) lewat API.",
    },
  ];

  // Contoh skenario penggunaan — BUKAN testimoni. Sengaja tanpa nama orang,
  // perusahaan, atau angka pengguna, karena belum ada pengguna sungguhan untuk dikutip.
  const useCases = [
    {
      name: "Tim Engineering", colorIdx: 0,
      context: "Sprint planning & stand-up",
      desc: "Tugas yang disebut di rapat jadi action item lengkap dengan PIC dan tenggat, langsung bisa dipantau dari dashboard.",
    },
    {
      name: "Produk & Riset", colorIdx: 1,
      context: "Interview pengguna & FGD",
      desc: "Transkrip berlabel pembicara memudahkan mengutip ulang jawaban responden tanpa memutar rekaman dari awal.",
    },
    {
      name: "Manajemen Proyek", colorIdx: 2,
      context: "Rapat koordinasi lintas tim",
      desc: "Ringkasan dan daftar keputusan dikirim ke semua peserta, jadi tidak ada lagi yang bertanya 'notulennya mana?'.",
    },
    {
      name: "HR & People", colorIdx: 3,
      context: "Rapat internal yang perlu terdokumentasi",
      desc: "Database dan file rekaman tersimpan di server organisasi sendiri. Pemrosesan AI tetap lewat API Gemini/OpenAI, jadi sesuaikan dengan kebijakan data kamu.",
    },
    {
      name: "Organisasi & Komunitas", colorIdx: 4,
      context: "Rapat rutin pengurus",
      desc: "Undangan email dan check-in lewat magic link tanpa perlu akun, jadi presensi peserta tercatat otomatis.",
    },
    {
      name: "Startup Kecil", colorIdx: 5,
      context: "Tim yang ingin hemat biaya tools",
      desc: "Tanpa biaya per pengguna: kamu cukup menanggung server sendiri dan pemakaian API AI sesuai kebutuhan.",
    },
  ];

  const features = [
    {
      dir: "normal" as const,
      icon: <Mic2 size={16} className="text-brand-600" />,
      tag: "Transkripsi",
      title: "Suara jadi teks. Otomatis.",
      desc: "Model AI (Gemini atau OpenAI) mengubah rekaman rapat jadi transkrip lengkap. Bahasa Indonesia, istilah teknis Inggris, sampai siapa yang berbicara — semua ditangani.",
      points: ["Transkrip lengkap per pembicara", "Deteksi siapa yang berbicara kapan", "Bahasa campuran ID/EN didukung"],
      visual: <TranscriptSVG />,
    },
    {
      dir: "reverse" as const,
      icon: <Brain size={16} className="text-brand-600" />,
      tag: "Ringkasan AI",
      title: "Poin penting tanpa baca semua.",
      desc: "Model AI menganalisis transkrip dan menghasilkan ringkasan eksekutif, daftar keputusan, dan topik yang dibahas — dalam hitungan menit setelah rapat selesai.",
      points: ["Ringkasan eksekutif 1 paragraf", "Daftar keputusan terstruktur", "Topik utama otomatis terdeteksi"],
      visual: <BrainSVG />,
    },
    {
      dir: "normal" as const,
      icon: <ListChecks size={16} className="text-brand-600" />,
      tag: "Action Items",
      title: "Tugas tidak lagi tercecer di chat.",
      desc: "AI mendeteksi setiap tugas yang disebutkan dalam rapat, lengkap dengan PIC dan tenggat waktu. Otomatis terorganisir, bisa dikelola langsung dari dashboard.",
      points: ["Deteksi PIC dari konteks percakapan", "Tenggat waktu otomatis terdeteksi", "Pantau status per peserta"],
      visual: <ChecklistSVG />,
    },
  ];

  const navLinks: [string, string][] = [
    ["#features", "Fitur"],
    ["#cara-kerja", "Cara Kerja"],
    ["#cocok-untuk", "Cocok Untuk"],
    ["#faq", "FAQ"],
  ];

  return (
    <div className="min-h-screen bg-white text-ink-900 font-sans selection:bg-brand-100 overflow-x-hidden">

      {/* ── NAVBAR ── */}
      <header className="sticky top-0 z-50 border-b border-ink-100 bg-white/95 backdrop-blur-md">
        <div className="max-w-7xl mx-auto px-6 h-16 flex items-center justify-between">
          <Link href="/" className="flex items-center">
            <KiokuLogo />
          </Link>

          <nav className="hidden md:flex items-center gap-8 text-sm text-ink-500">
            <Link href="/overview" className="relative group hover:text-ink-900 transition py-1">
              Overview
              <span className="absolute bottom-0 left-0 h-0.5 w-0 bg-brand-500 rounded-full transition-all duration-300 group-hover:w-full" />
            </Link>
            {navLinks.map(([href, label]) => (
              <a key={href} href={href} className="relative group hover:text-ink-900 transition py-1">
                {label}
                <span className="absolute bottom-0 left-0 h-0.5 w-0 bg-brand-500 rounded-full transition-all duration-300 group-hover:w-full" />
              </a>
            ))}
          </nav>

          <div className="flex items-center gap-3">
            {!isLoggedIn && (
              <Link href="/login" className="hidden sm:block text-sm font-medium text-ink-600 hover:text-ink-900 transition px-3 py-2">
                Masuk
              </Link>
            )}
            <Link href={primaryHref} className="text-sm font-semibold bg-brand-900 hover:bg-brand-800 text-white px-5 py-2 rounded-lg transition shadow-md shadow-ink-900/5">
              {isLoggedIn ? "Buka Dashboard" : "Mulai Gratis"}
            </Link>
            <button onClick={() => setMenuOpen(!menuOpen)} className="md:hidden p-2 text-ink-500 hover:text-ink-900 transition">
              {menuOpen ? <X size={20} /> : <Menu size={20} />}
            </button>
          </div>
        </div>

        {menuOpen && (
          <div className="md:hidden border-t border-ink-100 bg-white animate-fade-in">
            <div className="px-6 py-4 space-y-1">
              <Link href="/overview" onClick={() => setMenuOpen(false)}
                className="block text-sm text-ink-600 hover:text-ink-900 py-2.5 border-b border-ink-50 transition">
                Overview Kioku
              </Link>
              {navLinks.map(([href, label]) => (
                <a key={href} href={href} onClick={() => setMenuOpen(false)}
                  className="block text-sm text-ink-600 hover:text-ink-900 py-2.5 border-b border-ink-50 last:border-0 transition">
                  {label}
                </a>
              ))}
              <Link href={isLoggedIn ? "/meetings" : "/login"} onClick={() => setMenuOpen(false)} className="block text-sm text-ink-500 py-2.5">
                {isLoggedIn ? "Buka Dashboard" : "Masuk"}
              </Link>
            </div>
          </div>
        )}
      </header>

      {/* ── HERO ── */}
      <section className="relative overflow-hidden min-h-[80vh] flex items-center">
        <div className="absolute inset-0 pointer-events-none">
          <div className="absolute top-16 left-[5%] w-80 h-80 rounded-full bg-brand-200/30 blur-3xl" />
          <div className="absolute top-28 right-[5%] w-96 h-96 rounded-full bg-paper blur-3xl" />
        </div>
        <div className="absolute inset-0" style={{
          backgroundImage: "linear-gradient(rgba(75,105,147,0.045) 1px,transparent 1px),linear-gradient(90deg,rgba(75,105,147,0.045) 1px,transparent 1px)",
          backgroundSize: "60px 60px",
        }} />

        <div className="relative max-w-7xl mx-auto px-6 py-20 w-full">
          <div className="grid lg:grid-cols-2 gap-14 items-center">

            {/* Left */}
            <div className="animate-fade-in">
              <div className="inline-flex items-center gap-2 px-3 py-1.5 rounded-full bg-brand-50 border border-brand-200 text-brand-700 text-xs font-semibold mb-8">
                <span className="relative flex h-2 w-2">
                  <span className="animate-ping absolute h-full w-full rounded-full bg-emerald-400 opacity-75" />
                  <span className="h-2 w-2 rounded-full bg-emerald-500" />
                </span>
                Self-hosted · Transkripsi &amp; Ringkasan AI
              </div>

              <h1 className="text-5xl md:text-6xl font-extrabold tracking-tight leading-[1.1] mb-6">
                <span className="text-ink-900">Notulen Rapat</span>
                <br />
                <span className="text-brand-600 inline-block">
                  Tulis Sendiri.
                </span>
                <br />
                <span className="text-ink-700 text-4xl md:text-5xl font-bold">Biarkan AI yang Kerja.</span>
              </h1>

              <p className="text-ink-500 text-lg leading-relaxed mb-8 max-w-md">
                Tak ada lagi WA <em className="not-italic font-semibold text-ink-700">&ldquo;notulennya mana?&rdquo;</em>. Upload rekaman — transkrip, ringkasan, dan action items disusun otomatis, tinggal ditinjau lalu dikirim ke semua peserta.
              </p>

              <div className="flex flex-col sm:flex-row gap-3 mb-10">
                <Link href={primaryHref}
                  className="inline-flex items-center justify-center gap-2 bg-brand-900 hover:bg-brand-800 text-white font-semibold px-7 py-3.5 rounded-xl transition shadow-xl shadow-ink-900/5 text-sm">
                  {isLoggedIn ? "Buka Dashboard" : "Coba Sekarang"} <ArrowRight size={15} />
                </Link>
                <a href="#cara-kerja"
                  className="inline-flex items-center justify-center gap-2 bg-white hover:bg-ink-50 border border-ink-200 hover:border-ink-300 text-ink-700 font-semibold px-7 py-3.5 rounded-xl transition text-sm">
                  Lihat Cara Kerja
                </a>
              </div>

              {/* Untuk siapa — bukan klaim jumlah pengguna */}
              <div className="flex flex-wrap items-center gap-2 text-xs text-ink-500">
                <span className="font-semibold text-ink-700">Cocok untuk:</span>
                {["Rapat kantor", "FGD", "Interview", "Rapat online"].map((t) => (
                  <span key={t} className="px-2.5 py-1 rounded-full bg-ink-100 border border-ink-200">{t}</span>
                ))}
              </div>
            </div>

            {/* Right — 3D panel */}
            <div className="hidden lg:block">
              <div className="relative" style={{ perspective: "1200px" }}>
                <div className="absolute -inset-6 bg-brand-500/10 rounded-3xl blur-2xl" />
                <div className="relative bg-white border border-ink-200 rounded-2xl overflow-hidden shadow-2xl"
                  style={{ transform: "rotateY(-8deg) rotateX(3deg)", transformStyle: "preserve-3d" }}>

                  {/* Panel header */}
                  <div className="flex items-center justify-between px-4 py-3 bg-ink-50 border-b border-ink-100">
                    <div className="flex items-center gap-2">
                      <div className="h-5 w-5 rounded-md bg-brand-900" />
                      <span className="text-xs font-bold text-ink-800">Kioku</span>
                    </div>
                    <div className="flex gap-1.5">
                      <div className="w-2.5 h-2.5 rounded-full bg-rose-400/60" />
                      <div className="w-2.5 h-2.5 rounded-full bg-amber-400/60" />
                      <div className="w-2.5 h-2.5 rounded-full bg-emerald-400/60" />
                    </div>
                  </div>

                  <div className="p-5 space-y-4 bg-white">
                    {/* Meeting info */}
                    <div className="flex items-start justify-between">
                      <div>
                        <p className="text-[9px] text-ink-400 uppercase tracking-wider mb-0.5">Sedang diproses</p>
                        <p className="text-sm font-bold text-ink-900">Evaluasi Q2 2025</p>
                        <p className="text-[10px] text-ink-400 mt-0.5">14 peserta · 58 menit</p>
                      </div>
                      <div className="bg-amber-50 border border-amber-200 text-amber-600 text-[9px] font-bold px-2 py-1 rounded-full shrink-0">
                        AI Memproses...
                      </div>
                    </div>

                    {/* Waveform */}
                    <div className="bg-ink-900 rounded-xl p-4">
                      <p className="text-[9px] text-ink-500 mb-2 uppercase tracking-wider">Audio Rekaman</p>
                      <div className="flex items-end gap-[3px]" style={{ height: "40px" }}>
                        {WAVE_HEIGHTS.map((h, i) => (
                          <div key={i} className={`w-1 rounded-full ${WAVE_COLORS[i % WAVE_COLORS.length]} animate-waveform`}
                            style={{ animationDelay: `${(i * 0.07) % 1.2}s`, minHeight: "4px", height: `${h}px` }} />
                        ))}
                      </div>
                    </div>

                    {/* Transcript preview */}
                    <div className="space-y-1">
                      <p className="text-[9px] text-ink-400 uppercase tracking-wider">Transkrip</p>
                      {[
                        { speaker: "Audi",   line: "Oke, kita mulai review milestone Q2 dulu ya...", hl: true  },
                        { speaker: "Helena", line: "Dashboard sudah selesai, tinggal mobile view.",  hl: false },
                        { speaker: "Azmi",   line: "Model accuracy naik 3% setelah fine-tuning.",   hl: false },
                        { speaker: "Audi",   line: "Bagus. Action item: Helena deploy staging besok.", hl: true },
                      ].map((t, i) => (
                        <div key={i} className={`flex gap-2 p-1.5 rounded-lg ${t.hl ? "bg-brand-50" : ""}`}>
                          <span className="text-[9px] font-bold text-brand-500 w-10 shrink-0">{t.speaker}</span>
                          <span className="text-[9px] text-ink-500 leading-relaxed">{t.line}</span>
                        </div>
                      ))}
                    </div>

                    {/* Action items preview */}
                    <div className="border-t border-ink-100 pt-3">
                      <p className="text-[9px] text-ink-400 uppercase tracking-wider mb-2">Action Items (AI)</p>
                      <div className="space-y-1.5">
                        {[
                          { task: "Deploy staging environment", assignee: "HN", done: true  },
                          { task: "Fine-tuning model v2",       assignee: "AZ", done: false },
                          { task: "Review sprint backlog",      assignee: "AU", done: false },
                        ].map((item, i) => (
                          <div key={i} className="flex items-center gap-2">
                            <div className={`h-3.5 w-3.5 rounded-full border-2 shrink-0 flex items-center justify-center ${item.done ? "bg-emerald-500 border-emerald-500" : "border-ink-300"}`}>
                              {item.done && (
                                <svg width="7" height="5" viewBox="0 0 7 5" fill="none">
                                  <path d="M1 2.5L2.5 4L6 1" stroke="white" strokeWidth="1.5" strokeLinecap="round" />
                                </svg>
                              )}
                            </div>
                            <span className={`text-[9px] flex-1 ${item.done ? "line-through text-ink-400" : "text-ink-700"}`}>{item.task}</span>
                            <Avatar name={item.assignee} colorIdx={i} size={14} />
                          </div>
                        ))}
                      </div>
                    </div>
                  </div>
                </div>

                <div className="animate-float absolute -top-3 -right-5 bg-emerald-500 text-white text-[10px] font-bold px-3 py-1.5 rounded-full shadow-lg shadow-emerald-500/30 whitespace-nowrap">
                  ✓ Notulen Terkirim
                </div>
                <div className="animate-float-delay absolute -bottom-3 -left-5 bg-white border border-ink-200 text-ink-700 text-[10px] font-medium px-3 py-1.5 rounded-full shadow-xl whitespace-nowrap">
                  Merangkum rapat…
                </div>
              </div>
            </div>

          </div>
        </div>
      </section>

      {/* ── MARQUEE ── */}
      <div className="bg-ink-900 border-y border-ink-800 py-4 overflow-hidden">
        <div className="flex animate-marquee whitespace-nowrap">
          {[...MARQUEE, ...MARQUEE].map(({ icon: Icon, text }, i) => (
            <span key={i} className="inline-flex items-center gap-2 mx-8 text-sm">
              <Icon size={15} className="text-seal-400" aria-hidden="true" />
              <span className="font-semibold text-white">{text}</span>
            </span>
          ))}
        </div>
      </div>

      {/* ── FEATURES ── */}
      <section id="features" ref={featuresRef} className="py-20 border-b border-ink-100">
        <div className="max-w-6xl mx-auto px-6">
          <div className="text-center max-w-xl mx-auto mb-20">
            <p className="text-brand-600 text-xs font-bold uppercase tracking-widest mb-3">Fitur Unggulan</p>
            <h2 className="text-3xl md:text-4xl font-extrabold text-ink-900 mb-4 leading-tight">
              Semua yang kamu butuhkan,{" "}
              <span className="text-brand-600">dalam satu tempat</span>
            </h2>
            <p className="text-ink-400 text-sm leading-relaxed">Fokus diskusi. Dokumentasi bukan urusan kamu lagi.</p>
          </div>

          <div className="space-y-16">
            {features.map((f, idx) => (
              <div key={f.tag}
                className={`flex flex-col ${f.dir === "reverse" ? "md:flex-row-reverse" : "md:flex-row"} gap-12 md:gap-16 items-center ${featuresVisible ? "animate-slide-up" : "opacity-0"}`}
                style={{ animationDelay: `${idx * 0.15}s` }}>

                {/* Text */}
                <div className="flex-1 min-w-0">
                  <div className="inline-flex items-center gap-2 bg-brand-50 border border-brand-100 px-3 py-1 rounded-full text-brand-700 text-xs font-bold mb-5 uppercase tracking-wide">
                    {f.icon}
                    {f.tag}
                  </div>
                  <h3 className="text-2xl md:text-3xl font-extrabold text-ink-900 mb-4 leading-tight">{f.title}</h3>
                  <p className="text-ink-500 leading-relaxed mb-6 text-sm">{f.desc}</p>
                  <ul className="space-y-2.5">
                    {f.points.map((p) => (
                      <li key={p} className="flex items-center gap-2.5 text-sm text-ink-600">
                        <span className="h-5 w-5 rounded-full bg-emerald-50 border border-emerald-200 flex items-center justify-center shrink-0">
                          <svg width="8" height="6" viewBox="0 0 8 6" fill="none">
                            <path d="M1 3l2 2 4-4" stroke="#22c55e" strokeWidth="1.5" strokeLinecap="round" />
                          </svg>
                        </span>
                        {p}
                      </li>
                    ))}
                  </ul>
                </div>

                {/* Visual */}
                <div className="flex-1 w-full max-w-sm md:max-w-none">
                  <div className="aspect-[340/220] bg-white border border-ink-200 rounded-2xl overflow-hidden shadow-lg hover:shadow-xl hover:border-brand-200 transition-all duration-300">
                    {f.visual}
                  </div>
                </div>
              </div>
            ))}
          </div>
        </div>
      </section>

      {/* ── CARA KERJA — Vertical Timeline ── */}
      <section id="cara-kerja" ref={stepsRef} className="py-20 bg-ink-50 border-b border-ink-100">
        <div className="max-w-3xl mx-auto px-6">
          <div className="text-center mb-12">
            <p className="text-brand-600 text-xs font-bold uppercase tracking-widest mb-3">Cara Kerja</p>
            <h2 className="text-3xl md:text-4xl font-extrabold text-ink-900 mb-4 leading-tight">
              Dari rekaman ke notulen,{" "}
              <span className="text-brand-600">tiga langkah.</span>
            </h2>
            <p className="text-ink-400 text-sm">Upload sekali. Semua beres otomatis.</p>
          </div>

          <div className="relative pl-12">
            {/* Vertical line */}
            <div className="absolute left-4 top-3 bottom-3 w-px bg-brand-200" />

            <div className="space-y-10">
              {[
                {
                  step: "01", icon: <Upload size={18} className="text-brand-600" />,
                  title: "Upload Rekaman",
                  desc: maxSizeLabel
                    ? `Drag & drop file audio atau video hasil rapat. Maksimal ${maxSizeLabel}.`
                    : "Drag & drop file audio atau video hasil rapat.",
                  badge: formatsLabel ? `Format: ${formatsLabel.toLowerCase()}` : "Format audio & video populer",
                },
                {
                  step: "02", icon: <Zap size={18} className="text-brand-600" />,
                  title: "AI Memproses",
                  desc: "Audio ditranskripsi dan diringkas oleh model AI (Gemini atau OpenAI) lewat API, lengkap dengan label pembicara, keputusan, dan action items. Aplikasi dan database tetap di server kamu.",
                  badge: "Diproses otomatis di background",
                },
                {
                  step: "03", icon: <Mail size={18} className="text-brand-600" />,
                  title: "Notulen Dikirim",
                  desc: "Transkrip, ringkasan, dan action items muncul di dashboard sebagai draft. Setelah organizer meninjau dan menerbitkan, notulen dikirim lewat email ke semua peserta.",
                  badge: "Email ke seluruh peserta",
                },
              ].map((s, i) => (
                <div key={s.step}
                  className={`relative ${stepsVisible ? "animate-slide-up" : "opacity-0"}`}
                  style={{ animationDelay: `${i * 0.18}s` }}>

                  {/* Dot */}
                  <div className="absolute -left-12 top-4 flex items-center justify-center">
                    <div className="animate-pulse-ring absolute h-9 w-9 rounded-full bg-brand-200 opacity-50" />
                    <div className="relative h-7 w-7 rounded-full bg-white border-2 border-brand-400 flex items-center justify-center shadow-md z-10">
                      {s.icon}
                    </div>
                  </div>

                  <div className="bg-white border border-ink-200 rounded-2xl p-6 shadow-sm hover:border-brand-200 hover:shadow-md transition-all">
                    <div className="flex items-center gap-3 mb-3">
                      <span className="text-xs font-black text-ink-300 tracking-widest">{s.step}</span>
                      <h4 className="text-base font-bold text-ink-900">{s.title}</h4>
                    </div>
                    <p className="text-ink-500 text-sm leading-relaxed mb-3">{s.desc}</p>
                    <span className="text-xs text-brand-600 font-medium bg-brand-50 border border-brand-100 inline-block px-2.5 py-1 rounded-lg">{s.badge}</span>
                  </div>
                </div>
              ))}
            </div>
          </div>
        </div>
      </section>

      {/* ── METRICS BAR ── */}
      <section ref={metricsRef} className="bg-white border-y border-ink-100 py-16">
        <div className="max-w-5xl mx-auto px-6">
          <div className="grid grid-cols-2 md:grid-cols-4 gap-10 text-center">
            {[
              { num: "3",     label: "langkah dari rekaman ke notulen" },
              { num: "ID+EN", label: "bahasa campuran dalam satu rapat" },
              { num: "PDF",   label: "notulen siap diunduh & dibagikan" },
              { num: "0",     label: "biaya per pengguna" },
            ].map((m, i) => (
              <div key={i} className={metricsVisible ? "animate-slide-up" : "opacity-0"}
                style={{ animationDelay: `${i * 0.1}s` }}>
                <p className="text-4xl md:text-5xl font-black mb-2 leading-none text-brand-600">{m.num}</p>
                <p className="text-ink-500 text-xs leading-relaxed max-w-[120px] mx-auto">{m.label}</p>
              </div>
            ))}
          </div>
        </div>
      </section>

      {/* ── COCOK UNTUK (contoh skenario, bukan testimoni) ── */}
      <section id="cocok-untuk" ref={testiRef} className="py-20 border-b border-ink-100">
        <div className="max-w-6xl mx-auto px-6">
          <div className="text-center mb-12">
            <p className="text-brand-600 text-xs font-bold uppercase tracking-widest mb-3">Cocok Untuk</p>
            <h2 className="text-3xl md:text-4xl font-extrabold text-ink-900 mb-4">
              Satu alat untuk{" "}
              <span className="text-brand-600">banyak jenis rapat</span>
            </h2>
            <p className="text-ink-400 text-sm">Contoh skenario penggunaan Kioku di berbagai tim.</p>
          </div>

          <div className={`grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-5 ${testiVisible ? "animate-fade-in" : "opacity-0"}`}>
            {useCases.map((u) => (
              <div key={u.name}
                className="bg-white border border-ink-200 hover:border-ink-300 rounded-2xl p-6 shadow-sm hover:shadow-md transition-all duration-300">
                <div className="flex items-center gap-3 mb-4">
                  <Avatar name={u.name} colorIdx={u.colorIdx} size={36} />
                  <div>
                    <p className="text-sm font-bold text-ink-900">{u.name}</p>
                    <p className="text-xs text-brand-500 font-medium">{u.context}</p>
                  </div>
                </div>
                <p className="text-ink-600 text-sm leading-relaxed">{u.desc}</p>
              </div>
            ))}
          </div>
        </div>
      </section>

      {/* ── FAQ ── */}
      <section id="faq" className="py-20 bg-ink-50 border-b border-ink-100">
        <div className="max-w-5xl mx-auto px-6">
          <div className="text-center mb-14">
            <p className="text-brand-600 text-xs font-bold uppercase tracking-widest mb-3">FAQ</p>
            <h2 className="font-display text-3xl font-extrabold text-ink-900 mb-3">Pertanyaan yang sering muncul</h2>
            <p className="text-ink-400 text-sm">Masih ada yang kurang jelas? Langsung aja coba dulu.</p>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            {faqs.map((faq, idx) => (
              <div key={idx}
                className={`bg-white border rounded-xl overflow-hidden transition-all duration-200 ${activeFaq === idx ? "border-brand-200 shadow-sm" : "border-ink-200 hover:border-ink-300"}`}>
                <button
                  onClick={() => setActiveFaq(activeFaq === idx ? null : idx)}
                  className="w-full px-6 py-5 flex items-start justify-between text-left gap-4">
                  <div className="flex items-start gap-3">
                    <span className={`shrink-0 font-display text-xs font-bold mt-0.5 ${activeFaq === idx ? "text-brand-600" : "text-ink-300"}`}>
                      {String(idx + 1).padStart(2, "0")}
                    </span>
                    <span className={`text-sm font-semibold ${activeFaq === idx ? "text-brand-700" : "text-ink-700"}`}>
                      {faq.question}
                    </span>
                  </div>
                  <span className={`shrink-0 h-6 w-6 rounded-full border flex items-center justify-center text-sm font-bold transition-all duration-300 ${activeFaq === idx ? "bg-brand-50 border-brand-200 text-brand-600 rotate-45" : "border-ink-200 text-ink-400"}`}>
                    +
                  </span>
                </button>
                <div className={`px-6 transition-all duration-300 ease-in-out overflow-hidden ${activeFaq === idx ? "max-h-40 pb-5" : "max-h-0"}`}>
                  <p className="pl-7 text-ink-500 text-sm leading-relaxed">{faq.answer}</p>
                </div>
              </div>
            ))}
          </div>
        </div>
      </section>

      {/* ── CTA ── */}
      <section className="relative bg-white border-y border-ink-100 py-20 overflow-hidden">
        <div className="relative max-w-2xl mx-auto px-6 text-center">
          <div className="inline-flex items-center gap-2 bg-brand-50 border border-brand-100 px-3 py-1.5 rounded-full text-xs font-semibold text-brand-600 mb-8">
            <span className="h-1.5 w-1.5 rounded-full bg-emerald-500 animate-pulse" />
            Gratis · Self-hosted · Open Source
          </div>
          <h2 className="text-4xl md:text-5xl font-extrabold mb-5 leading-tight text-ink-900">
            Mulai sekarang —<br /><span className="text-brand-600">gratis, selamanya.</span>
          </h2>
          <p className="text-ink-500 mb-10 leading-relaxed">
            Tidak ada biaya per pengguna. Database dan file rekaman di server sendiri.<br />Install sendiri, kontrol penuh.
          </p>
          <div className="flex flex-col sm:flex-row gap-3 justify-center">
            <Link href={primaryHref}
              className="inline-flex items-center justify-center gap-2 bg-brand-900 text-white hover:bg-brand-800 font-bold px-8 py-4 rounded-xl transition shadow-md shadow-ink-900/5 text-sm">
              {isLoggedIn ? "Buka Dashboard" : "Buat Akun Gratis"} <ArrowRight size={15} />
            </Link>
            <a href="#cara-kerja"
              className="inline-flex items-center justify-center gap-2 bg-white hover:bg-ink-50 border border-ink-200 text-ink-700 font-semibold px-8 py-4 rounded-xl transition text-sm">
              Pelajari Lebih Lanjut
            </a>
          </div>
          <div className="flex flex-wrap justify-center gap-4 mt-8 text-xs text-ink-400">
            {["✓ Self-hosted", "✓ Open source (MIT)", "✓ No per-seat fee"].map((t) => (
              <span key={t}>{t}</span>
            ))}
          </div>
        </div>
      </section>

      {/* ── FOOTER ── */}
      <footer className="bg-ink-900 py-12">
        <div className="max-w-6xl mx-auto px-6">
          <div className="flex flex-col md:flex-row justify-between gap-10 mb-10">
            <div>
              <KiokuLogo theme="dark" className="mb-3" />
              <p className="text-ink-400 text-xs leading-relaxed max-w-xs">
                Notulensi rapat otomatis dengan AI. Aplikasi, database, dan file rekaman di server kamu; transkripsi dan ringkasan diproses lewat API Gemini/OpenAI.
              </p>
            </div>
            <div className="flex gap-14">
              <div>
                <p className="text-xs font-bold text-ink-500 uppercase tracking-wider mb-3">Produk</p>
                <div className="space-y-2">
                  <Link href="/overview" className="block text-xs text-ink-400 hover:text-ink-200 transition">Overview Kioku</Link>
                  {navLinks.map(([href, label]) => (
                    <a key={href} href={href} className="block text-xs text-ink-400 hover:text-ink-200 transition">{label}</a>
                  ))}
                </div>
              </div>
              <div>
                <p className="text-xs font-bold text-ink-500 uppercase tracking-wider mb-3">Akun</p>
                <div className="space-y-2">
                  {isLoggedIn ? (
                    <Link href="/meetings" className="block text-xs text-ink-400 hover:text-ink-200 transition">Dashboard</Link>
                  ) : (
                    <>
                      <Link href="/login" className="block text-xs text-ink-400 hover:text-ink-200 transition">Masuk</Link>
                      <Link href="/register" className="block text-xs text-ink-400 hover:text-ink-200 transition">Daftar</Link>
                    </>
                  )}
                </div>
              </div>
            </div>
          </div>
          <div className="pt-6 border-t border-ink-800 flex flex-col sm:flex-row items-center justify-between gap-3">
            <p className="text-xs text-ink-600">© {new Date().getFullYear()} Kioku. Built for teams who value their data.</p>
            <p className="text-xs text-ink-700">Made with care · Self-hosted</p>
          </div>
        </div>
      </footer>

    </div>
  );
}
