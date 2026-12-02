import type { CSSProperties, ReactNode } from "react";
import type { Metadata } from "next";
import fs from "node:fs";
import path from "node:path";
import Image from "next/image";
import Link from "next/link";
import {
  ArrowRight, ArrowDown, CalendarDays, UserCheck, FileAudio, Brain,
  ListChecks, Mail, Search, FileText, ShieldCheck, MessagesSquare,
  Footprints, UserCog, Server, CheckCircle2, Loader2, Lightbulb,
  Volume2, TriangleAlert, Tags, Timer, CloudOff, LockKeyhole,
  Infinity as InfinityIcon, Layers, Sparkles, Mic, NotebookText, History,
} from "lucide-react";
import KiokuMark, { KIOKU_COLORS } from "@/components/brand/KiokuMark";
import KioAvatar, { type KioExpression } from "@/components/brand/KioAvatar";
import OverviewHeader from "./OverviewHeader";
import Reveal from "./Reveal";

const DESCRIPTION =
  "Kioku (記憶) berarti ingatan. Kenali apa itu Kioku, ceritanya, filosofinya, cara kerjanya, dan roadmap-nya.";

export const metadata: Metadata = {
  title: "Overview Kioku",
  description: DESCRIPTION,
  // Gambar preview dibuat oleh opengraph-image.tsx di folder ini.
  openGraph: {
    title: "Kioku — Ingatan bersama untuk setiap rapat",
    description: DESCRIPTION,
    type: "website",
    siteName: "Kioku",
    locale: "id_ID",
  },
  twitter: {
    card: "summary_large_image",
    title: "Kioku — Ingatan bersama untuk setiap rapat",
    description: DESCRIPTION,
  },
};

// Halaman overview publik (tanpa login). Isinya sengaja hanya menyebut fitur yang
// benar-benar ada, jujur soal pemrosesan AI lewat API cloud, dan contoh hasil
// ditandai sebagai ilustrasi.

// ── Pola latar ───────────────────────────────────────────────────────────────
const DOTS: CSSProperties = {
  backgroundImage: "radial-gradient(rgba(99,102,241,0.22) 1px, transparent 1px)",
  backgroundSize: "22px 22px",
};
const fade = (shape: string): CSSProperties => ({
  maskImage: shape,
  WebkitMaskImage: shape,
});

// ── Konten ───────────────────────────────────────────────────────────────────

// Potongan "ingatan" yang melayang di hero — dekorasi, menggambarkan hasil Kioku.
// Tiap kartu bisa dibaca sendiri (judul + keterangan) dan urutannya mengikuti alur
// Kioku: rekaman → ringkasan → tugas → notulen terkirim.
const FRAGMENTS = [
  { icon: Mic, title: "Rekaman rapat diunggah", detail: "Sprint review · 45 menit", pos: "top-24 left-[3%]", anim: "animate-float" },
  { icon: NotebookText, title: "Ringkasan siap ditinjau", detail: "3 keputusan · 5 tugas", pos: "top-56 right-[3%]", anim: "animate-float-delay" },
  { icon: ListChecks, title: "Tugas baru untuk Sari", detail: "Uji halaman pembayaran · Rabu", pos: "bottom-32 left-[5%]", anim: "animate-float-delay" },
  { icon: Mail, title: "Notulen terkirim", detail: "ke 8 peserta rapat", pos: "bottom-16 right-[6%]", anim: "animate-float" },
];

// ── Identitas (brand board tim) ───────────────────────────────────────────────
const SYMBOL_PARTS = [
  { title: "Huruf K", desc: "Identitas Kioku." },
  { title: "Lipatan / lembar", desc: "Representasi catatan, ringkasan, dan memori." },
  { title: "Alur menyatu", desc: "Konektivitas antara percakapan, ide, dan tindak lanjut." },
  { title: "Bintang", desc: "Insight, keputusan penting, dan nilai dari diskusi." },
];

const QUALITIES = [
  { icon: InfinityIcon, title: "Berkelanjutan", desc: "Percakapan menjadi pengetahuan yang terus bisa diakses." },
  { icon: Layers, title: "Terstruktur", desc: "Informasi dirangkum dan diorganisasi." },
  { icon: Sparkles, title: "Bermakna", desc: "Menyoroti insight, keputusan, dan tindak lanjut." },
];

const PALETTE = [
  { hex: KIOKU_COLORS.primary, name: "Primary", role: "Trust, focus", dark: true },
  { hex: KIOKU_COLORS.secondary, name: "Secondary", role: "Creative, modern", dark: true },
  { hex: KIOKU_COLORS.accent, name: "Accent", role: "Friendly, calm", dark: false },
  { hex: KIOKU_COLORS.background, name: "Background", role: "Clean, minimal", dark: false },
  { hex: KIOKU_COLORS.surface, name: "Surface", role: "Clarity", dark: false },
];

const KIO_EXPRESSIONS: { expression: KioExpression; label: string }[] = [
  { expression: "fokus", label: "Fokus" },
  { expression: "senang", label: "Senang" },
  { expression: "mempertimbangkan", label: "Mempertimbangkan" },
];

const VALUES = [
  { icon: Mic, title: "Capture", desc: "Merekam percakapan dan ide." },
  { icon: NotebookText, title: "Summarize", desc: "Merangkum poin penting." },
  { icon: Layers, title: "Organize", desc: "Menata informasi agar mudah dicari." },
  { icon: History, title: "Recall", desc: "Menghidupkan kembali pengetahuan kapan saja." },
];

const PRINCIPLES = [
  {
    icon: MessagesSquare,
    title: "Fokus berdiskusi, bukan mencatat",
    desc: "Setiap orang di ruangan bisa hadir penuh dalam percakapan. Mencatat bukan lagi tugas satu orang yang akhirnya tidak ikut berpikir.",
  },
  {
    icon: Footprints,
    title: "Setiap keputusan meninggalkan jejak",
    desc: "Keputusan dan tugas yang disepakati tercatat, bisa dicari kembali, dan punya penanggung jawab. Tidak lagi tercecer di chat.",
  },
  {
    icon: UserCog,
    title: "AI membantu, manusia memutuskan",
    desc: "AI menyusun draft notulen. Organizer meninjau dan menyuntingnya dulu sebelum diterbitkan ke peserta.",
  },
  {
    icon: Server,
    title: "Data organisasi di tangan sendiri",
    desc: "Aplikasi, database, dan file rekaman berjalan di server kamu. Untuk transkripsi dan ringkasan, audio dikirim ke penyedia AI (Gemini atau OpenAI) lewat API, dan hal ini kami sampaikan terbuka.",
  },
];

const LIFECYCLE = [
  {
    phase: "Sebelum rapat",
    color: "from-indigo-500 to-indigo-600",
    items: [
      { icon: CalendarDays, text: "Buat jadwal rapat: waktu, lokasi, agenda, dan daftar peserta" },
      { icon: Mail, text: "Undangan email otomatis, lengkap dengan konfirmasi kehadiran (RSVP)" },
    ],
  },
  {
    phase: "Saat rapat",
    color: "from-violet-500 to-violet-600",
    items: [
      { icon: UserCheck, text: "Check-in kehadiran lewat magic link, tanpa perlu akun" },
      { icon: FileAudio, text: "Rekam rapat seperti biasa, lalu unggah rekamannya" },
    ],
  },
  {
    phase: "Sesudah rapat",
    color: "from-purple-500 to-purple-600",
    items: [
      { icon: Brain, text: "AI menyusun transkrip, ringkasan, keputusan, dan action items" },
      { icon: FileText, text: "Organizer meninjau draft, lalu notulen dikirim ke semua peserta" },
    ],
  },
];

// Contoh ilustrasi (bukan rapat sungguhan) untuk section "Sebelum & sesudah".
const SAMPLE_TRANSCRIPT = [
  { t: "00:02:14", who: "Rina", line: "Untuk launching, kita jadi rilis Jumat atau mundur?" },
  { t: "00:02:21", who: "Bima", line: "Kalau QA beres Kamis, Jumat aman. Tapi halaman pembayaran belum dites." },
  { t: "00:02:35", who: "Sari", line: "Pembayaran saya tes besok, paling lambat Rabu selesai." },
  { t: "00:02:41", who: "Rina", line: "Oke, jadi rilis Jumat. Bima tolong siapkan catatan rilis ya, Kamis." },
  { t: "00:02:50", who: "Bima", line: "Siap." },
];
const SAMPLE_ACTIONS = [
  { who: "Sari", task: "Uji halaman pembayaran", due: "Rabu" },
  { who: "Bima", task: "Siapkan catatan rilis", due: "Kamis" },
];

// Sekilas fitur — detail lengkapnya ada di landing page (#features), supaya
// overview fokus ke "kenapa & bagaimana", tidak mengulang landing.
const FEATURES = [
  { icon: CalendarDays, title: "Penjadwalan & undangan" },
  { icon: UserCheck, title: "Presensi digital" },
  { icon: Brain, title: "Transkrip & ringkasan AI" },
  { icon: ListChecks, title: "Action items" },
  { icon: FileText, title: "Notulen PDF" },
  { icon: Search, title: "Pencarian rapat" },
];

// Alur di balik layar. `where` menandai di mana langkah itu berjalan.
type Where = "server" | "ai" | "human";
const WHERE: Record<Where, { label: string; dot: string; ring: string; badge: string }> = {
  server: { label: "Server kamu",  dot: "bg-emerald-500", ring: "from-emerald-400 to-emerald-600", badge: "text-emerald-700 bg-emerald-50 border-emerald-200" },
  ai:     { label: "Penyedia AI",  dot: "bg-violet-500",  ring: "from-indigo-500 to-violet-600",  badge: "text-violet-700 bg-violet-50 border-violet-200" },
  human:  { label: "Manusia",      dot: "bg-amber-500",   ring: "from-amber-400 to-orange-500",   badge: "text-amber-700 bg-amber-50 border-amber-200" },
};
const FLOW: { icon: typeof FileAudio; title: string; desc: string; where: Where }[] = [
  { icon: FileAudio, title: "Rekaman rapat", desc: "Diunggah organizer dan disimpan di server kamu.", where: "server" },
  { icon: Brain, title: "Transkrip & pembicara", desc: "Audio diubah jadi teks per pembicara oleh model AI lewat API.", where: "ai" },
  { icon: ListChecks, title: "Ringkasan & tugas", desc: "AI menyusun ringkasan, keputusan, dan action items dari transkrip.", where: "ai" },
  { icon: UserCog, title: "Ditinjau organizer", desc: "Draft disunting dan disetujui manusia sebelum dibagikan.", where: "human" },
  { icon: Mail, title: "Dikirim ke peserta", desc: "Notulen dikirim lewat email dari server kamu.", where: "server" },
];

const LIMITS = [
  { icon: Volume2, title: "Kualitas audio menentukan hasil", desc: "Rekaman yang jauh dari mikrofon atau di ruangan bising membuat transkrip lebih sering salah dengar." },
  { icon: TriangleAlert, title: "AI bisa keliru", desc: "Nama, angka, atau siapa mengerjakan apa bisa salah tangkap. Karena itu notulen selalu ditinjau organizer dulu." },
  { icon: Tags, title: "Label pembicara perlu dicek", desc: "AI membedakan pembicara, tapi belum tentu tahu nama orangnya. Organizer bisa menyesuaikan nama saat meninjau." },
  { icon: Timer, title: "Ada batas ukuran & durasi", desc: "Setiap server Kioku menetapkan batas ukuran file dan durasi per rekaman." },
  { icon: CloudOff, title: "Butuh koneksi ke penyedia AI", desc: "Kalau layanan AI sedang bermasalah, pemrosesan bisa gagal dan perlu dicoba ulang." },
  { icon: LockKeyhole, title: "Pertimbangkan untuk rapat sangat rahasia", desc: "Audio dan transkrip dikirim ke penyedia AI. Sesuaikan dengan kebijakan data organisasimu." },
];

// Screenshot aplikasi asli. Taruh file di frontend/public/overview/ — section ini
// otomatis muncul hanya untuk file yang ada (dicek saat build), jadi tidak pernah
// tampil kotak kosong.
const SCREENSHOTS = [
  { file: "meeting.png", title: "Halaman rapat", caption: "Ringkasan AI, transkrip per pembicara, dan action items dalam satu halaman." },
  { file: "dashboard.png", title: "Dashboard", caption: "Semua rapat dan status pemrosesannya." },
  { file: "action-items.png", title: "Tugas Saya", caption: "Action items lintas rapat, lengkap dengan tenggat." },
].filter((s) => fs.existsSync(path.join(process.cwd(), "public", "overview", s.file)));

const ROADMAP = [
  {
    status: "Sudah tersedia",
    icon: CheckCircle2,
    tone: "text-emerald-600 bg-emerald-50 border-emerald-200",
    items: [
      "Jadwal rapat, undangan email, dan RSVP",
      "Check-in kehadiran lewat magic link",
      "Unggah rekaman (MP3, WAV, M4A, MP4)",
      "Transkrip, ringkasan, keputusan, dan action items",
      "Tinjau & sunting notulen sebelum diterbitkan",
      "Notulen PDF dan pencarian rapat",
      "Login Google & sinkron Google Calendar",
    ],
  },
  {
    status: "Sedang dikerjakan",
    icon: Loader2,
    tone: "text-amber-600 bg-amber-50 border-amber-200",
    items: [
      "Rekam langsung di browser, termasuk audio tab untuk rapat online",
      "Identitas visual baru (Kioku Mark, maskot Kio, palet warna) di seluruh aplikasi",
    ],
  },
  {
    status: "Ide berikutnya",
    icon: Lightbulb,
    tone: "text-indigo-600 bg-indigo-50 border-indigo-200",
    note: "Belum dijadwalkan",
    items: [
      "Tanya-jawab isi rapat dengan AI",
      "Rapat berulang (mis. sprint mingguan)",
      "Transkripsi langsung saat rapat berjalan",
      "Integrasi Slack / Microsoft Teams",
    ],
  },
];

const TEAM = [
  { name: "Audi", role: "Koordinator & Backend" },
  { name: "Helena", role: "Frontend" },
  { name: "Azmi", role: "Machine Learning" },
];

function SectionLabel({ children, light = false }: { children: ReactNode; light?: boolean }) {
  return (
    <p className={`text-xs font-bold uppercase tracking-widest mb-3 ${light ? "text-indigo-300" : "text-indigo-600"}`}>
      {children}
    </p>
  );
}

export default function OverviewPage() {
  return (
    <div className="relative min-h-screen bg-white text-slate-900 font-sans selection:bg-indigo-100 overflow-x-hidden">

      {/* ── Latar hero (di belakang header transparan) ── */}
      <div aria-hidden="true" className="pointer-events-none absolute inset-x-0 top-0 h-[860px] overflow-hidden">
        <div className="absolute inset-0 bg-gradient-to-b from-indigo-50/80 via-white to-white" />
        <div className="absolute -top-40 left-1/2 -translate-x-1/2 h-[560px] w-[900px] rounded-full bg-indigo-300/25 blur-3xl" />
        <div className="absolute top-40 -left-32 h-80 w-80 rounded-full bg-violet-300/25 blur-3xl" />
        <div className="absolute top-60 -right-24 h-96 w-96 rounded-full bg-purple-200/30 blur-3xl" />
        <div className="absolute inset-0" style={{ ...DOTS, ...fade("radial-gradient(ellipse 70% 60% at 50% 35%, black 30%, transparent 75%)") }} />
      </div>

      <OverviewHeader />

      {/* ── HERO: arti nama ── */}
      <section className="relative">
        {/* Potongan "ingatan" melayang — dekorasi, hanya layar lebar */}
        <div aria-hidden="true" className="hidden lg:block">
          {FRAGMENTS.map(({ icon: Icon, title, detail, pos, anim }) => (
            <div key={title}
              className={`${anim} absolute ${pos} flex items-center gap-3 rounded-2xl border border-slate-200 bg-white/90 backdrop-blur pl-2.5 pr-4 py-2.5 shadow-lg shadow-indigo-500/10`}>
              <span className="h-8 w-8 shrink-0 rounded-xl bg-indigo-50 flex items-center justify-center">
                <Icon size={15} className="text-indigo-600" />
              </span>
              <span className="text-left">
                <span className="block text-xs font-semibold text-slate-800">{title}</span>
                <span className="block text-[11px] text-slate-500">{detail}</span>
              </span>
            </div>
          ))}
        </div>

        <div className="relative max-w-4xl mx-auto px-6 pt-20 pb-28 text-center">
          <div className="inline-flex items-center gap-2 px-3 py-1.5 rounded-full bg-white/80 border border-indigo-200 text-indigo-700 text-xs font-semibold mb-10 shadow-sm">
            <span className="h-1.5 w-1.5 rounded-full bg-indigo-500" />
            Overview Kioku
          </div>

          <div className="relative inline-block mb-4">
            <div aria-hidden="true" className="absolute inset-0 -z-10 scale-150 rounded-full bg-gradient-to-br from-indigo-400/30 to-violet-400/30 blur-2xl" />
            <p className="text-8xl md:text-9xl font-bold tracking-wider bg-gradient-to-b from-slate-900 to-slate-600 bg-clip-text text-transparent" lang="ja">
              記憶
            </p>
          </div>
          <p className="text-slate-500 text-sm mb-10">
            <span className="italic font-medium text-slate-700">kioku</span>
            <span className="mx-2 text-slate-300">/</span>bahasa Jepang
            <span className="mx-2 text-slate-300">/</span>&ldquo;ingatan, memori&rdquo;
          </p>

          <h1 className="text-4xl md:text-6xl font-extrabold tracking-tight leading-[1.1] mb-6">
            Ingatan bersama{" "}
            <span className="bg-gradient-to-r from-indigo-600 via-violet-500 to-purple-600 bg-clip-text text-transparent">
              untuk setiap rapat.
            </span>
          </h1>
          <p className="text-slate-500 text-lg leading-relaxed max-w-2xl mx-auto mb-10">
            Rapat menghasilkan keputusan, ide, dan janji tindak lanjut. Tanpa catatan yang baik,
            semua itu cepat terlupa. Kioku membantu tim <em className="not-italic font-semibold text-slate-700">mengingat</em> apa
            yang dibicarakan, apa yang diputuskan, dan siapa mengerjakan apa.
          </p>

          <div className="flex flex-col sm:flex-row gap-3 justify-center">
            <Link href="/"
              className="inline-flex items-center justify-center gap-2 bg-gradient-to-r from-indigo-500 to-violet-600 hover:from-indigo-400 hover:to-violet-500 text-white font-semibold px-7 py-3.5 rounded-xl transition shadow-xl shadow-indigo-500/25 text-sm">
              Mulai pakai Kioku <ArrowRight size={15} />
            </Link>
            <a href="#contoh"
              className="inline-flex items-center justify-center gap-2 bg-white/80 hover:bg-white border border-slate-200 text-slate-700 font-semibold px-7 py-3.5 rounded-xl transition text-sm">
              Lihat contoh hasil <ArrowDown size={15} />
            </a>
          </div>
        </div>
      </section>

      {/* ── CERITA ── */}
      <section id="cerita" className="relative scroll-mt-20 py-24 border-y border-slate-100 bg-white overflow-hidden">
        <p aria-hidden="true" lang="ja"
          className="pointer-events-none select-none absolute -right-10 top-1/2 -translate-y-1/2 text-[18rem] leading-none font-bold text-indigo-50">
          記
        </p>
        <Reveal className="relative max-w-5xl mx-auto px-6 grid md:grid-cols-5 gap-12">
          <div className="md:col-span-2">
            <SectionLabel>Cerita di balik Kioku</SectionLabel>
            <h2 className="text-3xl font-extrabold leading-tight mb-6">
              Rapat selesai.<br />Lalu, siapa yang ingat?
            </h2>
            <blockquote className="border-l-4 border-indigo-400 pl-4 text-slate-600 italic">
              &ldquo;Notulennya mana?&rdquo; adalah pesan yang terlalu sering muncul di grup setelah rapat.
            </blockquote>
          </div>
          <div className="md:col-span-3 space-y-4 text-slate-600 leading-relaxed">
            <p>
              Hampir semua orang yang sering rapat pernah mengalaminya: diskusi berjalan seru, keputusan
              diambil, tugas dibagi. Seminggu kemudian, tidak ada yang yakin lagi apa yang sebenarnya
              disepakati. Notulen ditulis seadanya oleh satu orang, terlambat dibagikan, dan action item
              tenggelam di antara pesan WhatsApp.
            </p>
            <p>
              Kioku dibangun oleh tim tiga orang untuk menjawab masalah itu. Ide awalnya sederhana: biarkan
              rekaman rapat yang &ldquo;mengingat&rdquo;, dan biarkan AI membantu merapikannya jadi notulen
              yang bisa langsung dipakai. Dari situ Kioku berkembang jadi alat yang menangani seluruh
              siklus rapat, dari undangan sampai tindak lanjut.
            </p>
            <p>
              Kami sengaja menjaga satu hal: manusia tetap memegang kendali. AI menyusun draft, tapi
              organizer yang memutuskan isi notulen sebelum dibagikan.
            </p>
          </div>
        </Reveal>
      </section>

      {/* ── IDENTITAS: Kioku Mark, makna simbol, palet, Kio, tagline ── */}
      <section id="identitas" className="relative scroll-mt-20 py-24 overflow-hidden bg-gradient-to-b from-[#F7F5FF] to-[#EDE9FF]">
        <div aria-hidden="true" className="absolute -top-32 -right-24 h-96 w-96 rounded-full bg-[#BFAFFF]/40 blur-3xl" />
        <div aria-hidden="true" className="absolute bottom-0 -left-32 h-96 w-96 rounded-full bg-[#7B61FF]/15 blur-3xl" />
        <div aria-hidden="true" className="absolute inset-0" style={{ ...DOTS, ...fade("linear-gradient(to bottom, black, transparent 40%)") }} />

        <div className="relative max-w-6xl mx-auto px-6">
          <div className="text-center max-w-2xl mx-auto mb-14">
            <SectionLabel>Identitas</SectionLabel>
            <h2 className="text-3xl md:text-4xl font-extrabold leading-tight mb-3 text-[#2A2266]">
              Kioku Mark, Kio, dan warna kami
            </h2>
            <p className="text-slate-500 text-sm">Setiap elemen visual Kioku punya makna yang berhubungan dengan ingatan dan rapat.</p>
          </div>

          {/* Baris 1: logo + pernyataan, makna simbol */}
          <div className="grid lg:grid-cols-2 gap-6">
            <Reveal className="rounded-3xl bg-white/90 border border-white shadow-xl shadow-[#4C3BBA]/10 p-8">
              <div className="flex flex-wrap items-center gap-6 mb-8">
                <div className="h-28 w-28 shrink-0 rounded-[28px] bg-gradient-to-br from-[#4C3BBA] to-[#2E2380] flex items-center justify-center shadow-lg shadow-[#4C3BBA]/40">
                  <KiokuMark size={80} tone="light" idPrefix="id-hero" />
                </div>
                <div>
                  <div className="flex items-center gap-3">
                    <span className="text-5xl font-extrabold tracking-tight text-[#2A2266]">Kioku</span>
                    <span lang="ja" className="rounded-lg bg-[#EDE9FF] px-2 py-0.5 text-lg font-bold text-[#4C3BBA]">記憶</span>
                  </div>
                  <p className="mt-1 text-xs font-bold tracking-[0.3em] text-[#7B61FF]">MEETING ASSISTANT</p>
                </div>
              </div>
              <p className="border-l-4 border-[#BFAFFF] pl-5 text-lg leading-relaxed text-slate-600">
                Asisten rapat yang <strong className="text-[#2A2266]">merekam, merangkum, mengorganisasi,</strong> dan{" "}
                <strong className="text-[#2A2266]">menghidupkan kembali</strong> informasi penting dari setiap diskusi.
              </p>
            </Reveal>

            <Reveal delay={0.1} className="rounded-3xl bg-white/90 border border-white shadow-xl shadow-[#4C3BBA]/10 p-8">
              <p className="text-xs font-bold uppercase tracking-wider text-[#7B61FF] mb-5">Makna simbol</p>
              <div className="flex flex-col sm:flex-row gap-6 items-center sm:items-start mb-6">
                <KiokuMark size={120} idPrefix="id-meaning" className="shrink-0" />
                <ul className="grid grid-cols-2 gap-x-5 gap-y-3 text-sm">
                  {SYMBOL_PARTS.map((part) => (
                    <li key={part.title}>
                      <p className="font-bold text-[#2A2266]">{part.title}</p>
                      <p className="text-xs text-slate-500 leading-relaxed">{part.desc}</p>
                    </li>
                  ))}
                </ul>
              </div>
              <ul className="space-y-3 border-t border-[#EDE9FF] pt-5">
                {QUALITIES.map(({ icon: Icon, title, desc }) => (
                  <li key={title} className="flex items-start gap-3">
                    <span className="h-9 w-9 shrink-0 rounded-xl bg-[#EDE9FF] flex items-center justify-center">
                      <Icon size={17} className="text-[#4C3BBA]" />
                    </span>
                    <span>
                      <span className="block text-sm font-bold text-[#2A2266]">{title}</span>
                      <span className="block text-xs text-slate-500">{desc}</span>
                    </span>
                  </li>
                ))}
              </ul>
            </Reveal>
          </div>

          {/* Baris 2: variasi ikon + palet warna */}
          <div className="grid lg:grid-cols-2 gap-6 mt-6">
            <Reveal className="rounded-3xl bg-white/90 border border-white shadow-xl shadow-[#4C3BBA]/10 p-8">
              <p className="text-xs font-bold uppercase tracking-wider text-[#7B61FF] mb-5">Variasi ikon aplikasi</p>
              <div className="flex flex-wrap justify-center sm:justify-start gap-5">
                <div className="h-24 w-24 rounded-[24px] bg-[#EDE9FF] flex items-center justify-center shadow-md">
                  <KiokuMark size={64} starColor={KIOKU_COLORS.secondary} idPrefix="id-icon-a" />
                </div>
                <div className="h-24 w-24 rounded-[24px] bg-white border border-[#EDE9FF] flex items-center justify-center shadow-md">
                  <KiokuMark size={64} starColor={KIOKU_COLORS.secondary} idPrefix="id-icon-b" />
                </div>
                <div className="h-24 w-24 rounded-[24px] bg-gradient-to-br from-[#4C3BBA] to-[#2E2380] flex items-center justify-center shadow-md shadow-[#4C3BBA]/40">
                  <KiokuMark size={64} tone="light" idPrefix="id-icon-c" />
                </div>
              </div>
            </Reveal>

            <Reveal delay={0.1} className="rounded-3xl bg-white/90 border border-white shadow-xl shadow-[#4C3BBA]/10 p-8">
              <p className="text-xs font-bold uppercase tracking-wider text-[#7B61FF] mb-5">Palet warna</p>
              <ul className="grid grid-cols-3 sm:grid-cols-5 gap-3">
                {PALETTE.map((c) => (
                  <li key={c.hex}>
                    <div
                      className="h-16 rounded-2xl border border-black/5 shadow-sm"
                      style={{ backgroundColor: c.hex }}
                    />
                    <p className="mt-2 text-xs font-bold text-[#2A2266] font-mono">{c.hex}</p>
                    <p className="text-[11px] text-slate-600">{c.name}</p>
                    <p className="text-[10px] text-slate-400">{c.role}</p>
                  </li>
                ))}
              </ul>
            </Reveal>
          </div>

          {/* Baris 3: maskot Kio */}
          <Reveal className="mt-6 rounded-3xl bg-white/90 border border-white shadow-xl shadow-[#4C3BBA]/10 p-8">
            <div className="grid lg:grid-cols-[auto_1fr] gap-10 items-center">
              <div className="flex flex-col items-center text-center lg:w-64">
                <div className="relative">
                  <div aria-hidden="true" className="absolute inset-4 rounded-full bg-[#BFAFFF]/50 blur-2xl" />
                  <KioAvatar expression="senang" size={170} className="relative animate-float" />
                </div>
                <span className="mt-2 rounded-full bg-[#7B61FF] px-5 py-1 text-lg font-extrabold text-white">Kio</span>
                <p className="mt-3 text-sm text-slate-600 leading-relaxed">
                  Teman rapat yang cerdas, ramah, dan selalu siap membantu mengelola setiap diskusi.
                </p>
              </div>
              <div>
                <p className="text-xs font-bold uppercase tracking-wider text-[#7B61FF] mb-5 text-center lg:text-left">Ekspresi Kio</p>
                <ul className="grid grid-cols-3 gap-4">
                  {KIO_EXPRESSIONS.map(({ expression, label }) => (
                    <li key={expression} className="flex flex-col items-center rounded-2xl bg-[#F7F5FF] border border-[#EDE9FF] py-5">
                      <KioAvatar expression={expression} size={96} />
                      <span className="mt-2 text-sm font-semibold text-[#2A2266]">{label}</span>
                    </li>
                  ))}
                </ul>
              </div>
            </div>
          </Reveal>

          {/* Baris 4: tagline + nilai utama */}
          <div className="mt-6 grid lg:grid-cols-[1fr_2fr] gap-6 items-stretch">
            <Reveal className="rounded-3xl bg-gradient-to-br from-[#4C3BBA] to-[#2E2380] p-8 text-white shadow-xl shadow-[#4C3BBA]/30 flex flex-col justify-center">
              <p className="text-xs font-bold uppercase tracking-wider text-[#BFAFFF] mb-4">Tagline</p>
              <p className="text-2xl md:text-3xl font-extrabold italic leading-snug">
                &ldquo;Rapat tanpa ribet catat.&rdquo;
              </p>
              <svg aria-hidden="true" viewBox="0 0 200 12" className="mt-3 w-40" fill="none">
                <path d="M2 9 C 60 1, 140 1, 198 7" stroke="#BFAFFF" strokeWidth="4" strokeLinecap="round" />
              </svg>
            </Reveal>
            <ul className="grid grid-cols-2 md:grid-cols-4 gap-4">
              {VALUES.map(({ icon: Icon, title, desc }, i) => (
                <li key={title}>
                  <Reveal delay={i * 0.08} className="h-full rounded-3xl bg-white/90 border border-white shadow-lg shadow-[#4C3BBA]/10 p-5 text-center">
                    <Icon size={26} className="mx-auto mb-3 text-[#4C3BBA]" />
                    <p className="font-extrabold text-[#2A2266]">{title}</p>
                    <p className="mt-1 text-xs text-slate-500 leading-relaxed">{desc}</p>
                  </Reveal>
                </li>
              ))}
            </ul>
          </div>
        </div>
      </section>

      {/* ── APA ITU & MASALAH ── */}
      <section className="py-24 bg-white">
        <div className="max-w-5xl mx-auto px-6 grid md:grid-cols-2 gap-12 items-start">
          <div>
            <SectionLabel>Apa itu Kioku</SectionLabel>
            <h2 className="text-2xl md:text-3xl font-extrabold mb-4 leading-tight">
              Aplikasi manajemen rapat dari awal sampai akhir.
            </h2>
            <p className="text-slate-500 leading-relaxed text-sm">
              Kioku menangani seluruh siklus rapat: menjadwalkan dan mengundang peserta, mencatat
              kehadiran, mengubah rekaman jadi notulen dengan bantuan AI, sampai mendistribusikan
              notulen dan memantau tindak lanjutnya. Kioku bersifat <strong className="text-slate-700">self-hosted</strong>:
              dipasang di server milik organisasi sendiri, dan open source.
            </p>
          </div>
          <div className="relative bg-gradient-to-br from-rose-50 to-white border border-rose-100 rounded-2xl p-6 shadow-sm">
            <p className="text-xs font-bold text-rose-500 uppercase tracking-wider mb-4">Masalah yang ingin diselesaikan</p>
            <ul className="space-y-3 text-sm text-slate-600">
              {[
                "Notulen ditulis manual, makan waktu, dan formatnya tidak konsisten.",
                "Action item terlewat karena tidak tercatat jelas siapa mengerjakan apa.",
                "Undangan, presensi, dan pembagian notulen tercecer di WhatsApp dan email.",
              ].map((t) => (
                <li key={t} className="flex gap-2.5">
                  <span className="mt-1.5 h-1.5 w-1.5 rounded-full bg-rose-400 shrink-0" />
                  {t}
                </li>
              ))}
            </ul>
          </div>
        </div>
      </section>

      {/* ── FILOSOFI ── */}
      <section id="filosofi" className="relative scroll-mt-20 py-24 bg-slate-50 border-y border-slate-100 overflow-hidden">
        <div aria-hidden="true" className="absolute inset-0" style={{ ...DOTS, ...fade("linear-gradient(to bottom, transparent, black 30%, black 70%, transparent)") }} />
        <div aria-hidden="true" className="absolute -top-24 right-0 h-72 w-72 rounded-full bg-indigo-200/40 blur-3xl" />
        <div className="relative max-w-5xl mx-auto px-6">
          <div className="text-center max-w-xl mx-auto mb-14">
            <SectionLabel>Filosofi</SectionLabel>
            <h2 className="text-2xl md:text-3xl font-extrabold leading-tight">Prinsip yang kami pegang</h2>
          </div>
          <div className="grid sm:grid-cols-2 gap-5">
            {PRINCIPLES.map(({ icon: Icon, title, desc }, i) => (
              <Reveal key={title} delay={i * 0.1} className="group relative bg-white border border-slate-200 rounded-2xl p-6 shadow-sm hover:shadow-lg hover:border-indigo-200 transition-[box-shadow,border-color] duration-300">
                <span aria-hidden="true" className="absolute top-5 right-6 text-4xl font-black text-slate-100 group-hover:text-indigo-100 transition">
                  0{i + 1}
                </span>
                <div className="h-11 w-11 rounded-xl bg-gradient-to-br from-indigo-500 to-violet-600 flex items-center justify-center mb-4 shadow-md shadow-indigo-500/20">
                  <Icon size={19} className="text-white" />
                </div>
                <h3 className="font-bold text-slate-900 mb-2">{title}</h3>
                <p className="text-sm text-slate-500 leading-relaxed">{desc}</p>
              </Reveal>
            ))}
          </div>
        </div>
      </section>

      {/* ── TUJUAN: siklus rapat ── */}
      <section className="py-24 bg-white">
        <div className="max-w-5xl mx-auto px-6">
          <div className="text-center max-w-xl mx-auto mb-14">
            <SectionLabel>Tujuan</SectionLabel>
            <h2 className="text-2xl md:text-3xl font-extrabold leading-tight mb-3">Satu alur untuk seluruh siklus rapat</h2>
            <p className="text-slate-400 text-sm">Dari sebelum rapat dimulai sampai tindak lanjutnya selesai.</p>
          </div>
          <div className="relative grid md:grid-cols-3 gap-5">
            {/* Garis penghubung antar fase (desktop) */}
            <div aria-hidden="true" className="hidden md:block absolute top-[22px] left-[16%] right-[16%] h-0.5 bg-gradient-to-r from-indigo-300 via-violet-300 to-purple-300" />
            {LIFECYCLE.map((p, i) => (
              <Reveal key={p.phase} delay={i * 0.12} className="relative bg-white border border-slate-200 rounded-2xl overflow-hidden shadow-sm">
                <div className={`bg-gradient-to-r ${p.color} px-5 py-3 text-white`}>
                  <span className="text-xs font-black opacity-70 mr-2">0{i + 1}</span>
                  <span className="text-sm font-bold">{p.phase}</span>
                </div>
                <ul className="p-5 space-y-4">
                  {p.items.map(({ icon: Icon, text }) => (
                    <li key={text} className="flex gap-3 text-sm text-slate-600">
                      <Icon size={16} className="text-indigo-500 shrink-0 mt-0.5" />
                      {text}
                    </li>
                  ))}
                </ul>
              </Reveal>
            ))}
          </div>
        </div>
      </section>

      {/* ── CONTOH HASIL: sebelum & sesudah (section gelap) ── */}
      <section id="contoh" className="relative scroll-mt-20 py-24 bg-slate-950 text-white overflow-hidden">
        <div aria-hidden="true" className="absolute inset-0 opacity-60" style={{
          backgroundImage: "radial-gradient(rgba(165,180,252,0.18) 1px, transparent 1px)",
          backgroundSize: "24px 24px",
          ...fade("radial-gradient(ellipse 80% 70% at 50% 50%, black 30%, transparent 80%)"),
        }} />
        <div aria-hidden="true" className="absolute -top-32 left-1/4 h-96 w-96 rounded-full bg-indigo-600/30 blur-3xl" />
        <div aria-hidden="true" className="absolute -bottom-32 right-1/4 h-96 w-96 rounded-full bg-violet-600/25 blur-3xl" />

        <div className="relative max-w-6xl mx-auto px-6">
          <div className="text-center max-w-2xl mx-auto mb-14">
            <SectionLabel light>Contoh hasil</SectionLabel>
            <h2 className="text-3xl md:text-4xl font-extrabold leading-tight mb-3">
              Dari obrolan rapat jadi notulen yang bisa ditindaklanjuti
            </h2>
            <p className="text-slate-400 text-sm">Contoh ilustrasi, bukan rekaman rapat sungguhan.</p>
          </div>

          <Reveal className="grid lg:grid-cols-[1fr_auto_1fr] gap-6 items-stretch">
            {/* Sebelum */}
            <div className="rounded-2xl border border-white/10 bg-white/5 backdrop-blur p-6">
              <div className="flex items-center justify-between mb-5">
                <p className="text-xs font-bold uppercase tracking-wider text-slate-400">Sebelum · transkrip mentah</p>
                <span className="text-[10px] text-slate-500 font-mono">rapat-sprint.m4a</span>
              </div>
              <div className="space-y-3 font-mono text-[13px]">
                {SAMPLE_TRANSCRIPT.map((l) => (
                  <p key={l.t} className="leading-relaxed">
                    <span className="text-slate-500">[{l.t}]</span>{" "}
                    <span className="text-indigo-300 font-semibold">{l.who}:</span>{" "}
                    <span className="text-slate-300">{l.line}</span>
                  </p>
                ))}
              </div>
            </div>

            {/* Panah */}
            <div className="flex lg:flex-col items-center justify-center gap-2 text-indigo-300">
              <div className="h-12 w-12 rounded-full bg-gradient-to-br from-indigo-500 to-violet-600 flex items-center justify-center shadow-lg shadow-indigo-500/40">
                <Brain size={20} className="text-white" />
              </div>
              <span className="text-[11px] font-semibold uppercase tracking-wider">Kioku</span>
              <ArrowRight size={18} className="hidden lg:block" />
              <ArrowDown size={18} className="lg:hidden" />
            </div>

            {/* Sesudah */}
            <div className="rounded-2xl bg-white text-slate-900 p-6 shadow-2xl shadow-indigo-900/40">
              <p className="text-xs font-bold uppercase tracking-wider text-indigo-600 mb-5">Sesudah · notulen Kioku</p>
              <div className="space-y-5 text-sm">
                <div>
                  <p className="text-[11px] font-bold uppercase tracking-wider text-slate-400 mb-1.5">Ringkasan</p>
                  <p className="text-slate-700 leading-relaxed">
                    Tim sepakat rilis hari Jumat, dengan syarat pengujian halaman pembayaran selesai paling lambat Rabu.
                  </p>
                </div>
                <div>
                  <p className="text-[11px] font-bold uppercase tracking-wider text-slate-400 mb-1.5">Keputusan</p>
                  <p className="flex gap-2 text-slate-700">
                    <CheckCircle2 size={16} className="text-emerald-500 shrink-0 mt-0.5" /> Rilis dijadwalkan hari Jumat.
                  </p>
                </div>
                <div>
                  <p className="text-[11px] font-bold uppercase tracking-wider text-slate-400 mb-2">Action items</p>
                  <div className="space-y-2">
                    {SAMPLE_ACTIONS.map((a) => (
                      <div key={a.task} className="flex items-center gap-3 rounded-lg border border-slate-200 px-3 py-2">
                        <span className="h-4 w-4 rounded-full border-2 border-slate-300 shrink-0" />
                        <span className="flex-1 text-slate-700">{a.task}</span>
                        <span className="text-xs font-semibold text-indigo-600 bg-indigo-50 px-2 py-0.5 rounded-full">{a.who}</span>
                        <span className="text-xs text-slate-400">{a.due}</span>
                      </div>
                    ))}
                  </div>
                </div>
              </div>
            </div>
          </Reveal>
        </div>
      </section>

      {/* ── SCREENSHOT APLIKASI (muncul hanya kalau file gambarnya ada) ── */}
      {SCREENSHOTS.length > 0 && (
        <section className="py-24 bg-white border-b border-slate-100">
          <div className="max-w-6xl mx-auto px-6">
            <div className="text-center max-w-xl mx-auto mb-14">
              <SectionLabel>Tampilan aplikasi</SectionLabel>
              <h2 className="text-2xl md:text-3xl font-extrabold leading-tight">Seperti ini Kioku dipakai</h2>
            </div>
            <div className={`grid gap-8 ${SCREENSHOTS.length > 1 ? "md:grid-cols-2" : ""}`}>
              {SCREENSHOTS.map((s, i) => (
                <figure key={s.file} className={i === 0 && SCREENSHOTS.length !== 2 ? "md:col-span-2" : ""}>
                  <div className="rounded-2xl border border-slate-200 bg-slate-100 p-2 shadow-xl shadow-slate-900/5">
                    <div className="flex gap-1.5 px-2 pb-2">
                      <span className="h-2.5 w-2.5 rounded-full bg-rose-300" />
                      <span className="h-2.5 w-2.5 rounded-full bg-amber-300" />
                      <span className="h-2.5 w-2.5 rounded-full bg-emerald-300" />
                    </div>
                    <div className="relative aspect-[16/10] overflow-hidden rounded-xl bg-white">
                      <Image
                        src={`/overview/${s.file}`}
                        alt={`Tangkapan layar Kioku: ${s.title}`}
                        fill
                        sizes="(min-width: 768px) 50vw, 100vw"
                        className="object-cover object-top"
                      />
                    </div>
                  </div>
                  <figcaption className="mt-3 text-sm">
                    <span className="font-semibold text-slate-800">{s.title}.</span>{" "}
                    <span className="text-slate-500">{s.caption}</span>
                  </figcaption>
                </figure>
              ))}
            </div>
          </div>
        </section>
      )}

      {/* ── DI BALIK LAYAR: alur data & siapa mengerjakan apa ── */}
      <section id="cara-kerja" className="relative scroll-mt-20 py-24 bg-white border-b border-slate-100 overflow-hidden">
        <div aria-hidden="true" className="absolute -bottom-24 -left-24 h-80 w-80 rounded-full bg-violet-200/40 blur-3xl" />
        <div className="relative max-w-6xl mx-auto px-6">
          <div className="text-center max-w-2xl mx-auto mb-16">
            <SectionLabel>Di balik layar</SectionLabel>
            <h2 className="text-2xl md:text-3xl font-extrabold leading-tight mb-3">Apa yang terjadi pada rekaman rapatmu</h2>
            <p className="text-slate-400 text-sm">Setiap langkah ditandai: berjalan di server kamu, di penyedia AI, atau dikerjakan manusia.</p>
          </div>

          <div className="relative">
            {/* Garis alur + titik mengalir: horizontal di desktop, vertikal di HP */}
            <div aria-hidden="true" className="hidden md:block absolute top-7 left-[10%] right-[10%] h-0.5 bg-gradient-to-r from-emerald-300 via-violet-300 to-emerald-300">
              <span className="animate-flow-dot-x absolute -top-[5px] h-3 w-3 -ml-1.5 rounded-full bg-violet-500 shadow-[0_0_12px_rgba(139,92,246,0.8)]" />
              <span className="animate-flow-dot-x absolute -top-[5px] h-3 w-3 -ml-1.5 rounded-full bg-indigo-400 shadow-[0_0_12px_rgba(99,102,241,0.8)]" style={{ animationDelay: "2s" }} />
            </div>
            <div aria-hidden="true" className="md:hidden absolute top-7 bottom-7 left-7 w-0.5 bg-gradient-to-b from-emerald-300 via-violet-300 to-emerald-300">
              <span className="animate-flow-dot-y absolute -left-[5px] h-3 w-3 -mt-1.5 rounded-full bg-violet-500 shadow-[0_0_12px_rgba(139,92,246,0.8)]" />
            </div>

            <ol className="relative grid md:grid-cols-5 gap-8 md:gap-4">
              {FLOW.map(({ icon: Icon, title, desc, where }, i) => (
                <li key={title}>
                  <Reveal delay={i * 0.1} className="flex md:flex-col items-start md:items-center gap-4 md:gap-0 md:text-center">
                    <div className={`relative z-10 h-14 w-14 shrink-0 rounded-2xl bg-gradient-to-br ${WHERE[where].ring} flex items-center justify-center shadow-lg ring-4 ring-white md:mb-4`}>
                      <Icon size={22} className="text-white" />
                      <span className="absolute -top-2 -right-2 h-6 w-6 rounded-full bg-white border border-slate-200 text-[10px] font-black text-slate-500 flex items-center justify-center">
                        {i + 1}
                      </span>
                    </div>
                    <div>
                      <span className={`inline-block text-[10px] font-bold px-2 py-0.5 rounded-full border mb-2 ${WHERE[where].badge}`}>
                        {WHERE[where].label}
                      </span>
                      <h3 className="font-bold text-slate-900 text-sm mb-1">{title}</h3>
                      <p className="text-xs text-slate-500 leading-relaxed md:max-w-[170px] md:mx-auto">{desc}</p>
                    </div>
                  </Reveal>
                </li>
              ))}
            </ol>
          </div>

          <Reveal className="mt-16 max-w-3xl mx-auto rounded-2xl border border-slate-200 bg-slate-50 p-6">
            <div className="flex items-center gap-2 mb-3">
              <ShieldCheck size={18} className="text-emerald-600" />
              <p className="font-bold text-slate-900 text-sm">Ke mana data rapat pergi?</p>
            </div>
            <ul className="grid sm:grid-cols-2 gap-3 text-sm text-slate-600">
              <li className="flex gap-2.5">
                <span className={`mt-1.5 h-2 w-2 rounded-full shrink-0 ${WHERE.server.dot}`} />
                <span><strong className="text-slate-800">Di server kamu:</strong> aplikasi, database, file rekaman, dan email.</span>
              </li>
              <li className="flex gap-2.5">
                <span className={`mt-1.5 h-2 w-2 rounded-full shrink-0 ${WHERE.ai.dot}`} />
                <span><strong className="text-slate-800">Ke penyedia AI:</strong> audio dan teks transkrip, dikirim ke Gemini atau OpenAI (sesuai pengaturan) lewat API.</span>
              </li>
            </ul>
          </Reveal>
        </div>
      </section>

      {/* ── BATASAN ── */}
      <section id="batasan" className="relative scroll-mt-20 py-24 bg-slate-50 border-b border-slate-100 overflow-hidden">
        <div aria-hidden="true" className="absolute inset-0" style={{ ...DOTS, ...fade("linear-gradient(to bottom, transparent, black 35%, black 65%, transparent)") }} />
        <div className="relative max-w-5xl mx-auto px-6">
          <div className="text-center max-w-2xl mx-auto mb-14">
            <SectionLabel>Batasan</SectionLabel>
            <h2 className="text-2xl md:text-3xl font-extrabold leading-tight mb-3">Yang perlu kamu tahu sebelum memakai</h2>
            <p className="text-slate-400 text-sm">Kioku membantu, tapi bukan sulap. Ini batasannya, supaya ekspektasinya tepat.</p>
          </div>
          <div className="grid sm:grid-cols-2 lg:grid-cols-3 gap-5">
            {LIMITS.map(({ icon: Icon, title, desc }, i) => (
              <Reveal key={title} delay={(i % 3) * 0.1} className="bg-white border border-slate-200 rounded-2xl p-6 shadow-sm">
                <div className="h-10 w-10 rounded-xl bg-amber-50 border border-amber-100 flex items-center justify-center mb-4">
                  <Icon size={18} className="text-amber-600" />
                </div>
                <h3 className="font-bold text-slate-900 mb-1.5 text-sm">{title}</h3>
                <p className="text-sm text-slate-500 leading-relaxed">{desc}</p>
              </Reveal>
            ))}
          </div>
        </div>
      </section>

      {/* ── SEKILAS FITUR (detail di landing page) ── */}
      <section className="py-16 bg-white border-b border-slate-100">
        <Reveal className="max-w-5xl mx-auto px-6 flex flex-col lg:flex-row items-center gap-6 lg:gap-10">
          <div className="shrink-0 text-center lg:text-left">
            <SectionLabel>Sekilas fitur</SectionLabel>
            <Link href="/#features" className="inline-flex items-center gap-1.5 text-sm font-semibold text-indigo-600 hover:text-indigo-700">
              Lihat detail fitur <ArrowRight size={14} />
            </Link>
          </div>
          <ul className="flex flex-wrap justify-center lg:justify-start gap-2">
            {FEATURES.map(({ icon: Icon, title }) => (
              <li key={title} className="inline-flex items-center gap-2 rounded-full border border-slate-200 bg-white px-3.5 py-2 text-sm text-slate-700 shadow-sm">
                <Icon size={15} className="text-indigo-500" />
                {title}
              </li>
            ))}
          </ul>
        </Reveal>
      </section>

      {/* ── STATUS & ROADMAP ── */}
      <section id="roadmap" className="relative scroll-mt-20 py-24 bg-slate-50 border-b border-slate-100 overflow-hidden">
        <div aria-hidden="true" className="absolute inset-0" style={{ ...DOTS, ...fade("linear-gradient(to bottom, transparent, black 40%, transparent)") }} />
        <div className="relative max-w-6xl mx-auto px-6">
          <div className="text-center max-w-xl mx-auto mb-14">
            <SectionLabel>Status &amp; roadmap</SectionLabel>
            <h2 className="text-2xl md:text-3xl font-extrabold leading-tight mb-3">Di mana Kioku sekarang</h2>
            <p className="text-slate-400 text-sm">Apa yang sudah bisa dipakai, apa yang sedang dibangun, dan ide ke depan.</p>
          </div>
          <div className="grid md:grid-cols-3 gap-5">
            {ROADMAP.map(({ status, icon: Icon, tone, items, note }, i) => (
              <Reveal key={status} delay={i * 0.12} className="bg-white border border-slate-200 rounded-2xl p-6 shadow-sm">
                <div className="flex items-center justify-between mb-5">
                  <span className={`inline-flex items-center gap-1.5 text-xs font-bold px-2.5 py-1 rounded-full border ${tone}`}>
                    <Icon size={13} /> {status}
                  </span>
                  {note && <span className="text-[11px] text-slate-400">{note}</span>}
                </div>
                <ul className="space-y-3">
                  {items.map((it) => (
                    <li key={it} className="flex gap-2.5 text-sm text-slate-600">
                      <span className="mt-2 h-1.5 w-1.5 rounded-full bg-slate-300 shrink-0" />
                      {it}
                    </li>
                  ))}
                </ul>
              </Reveal>
            ))}
          </div>
        </div>
      </section>

      {/* ── TIM ── */}
      <section className="py-20 bg-white">
        <div className="max-w-3xl mx-auto px-6 text-center">
          <SectionLabel>Tim</SectionLabel>
          <h2 className="text-2xl font-extrabold mb-8">Dibuat oleh</h2>
          <Reveal className="flex flex-wrap justify-center gap-4">
            {TEAM.map((m) => (
              <div key={m.name} className="flex items-center gap-3 bg-white border border-slate-200 rounded-2xl pl-3 pr-6 py-3 shadow-sm">
                <span className="h-10 w-10 rounded-full bg-gradient-to-br from-indigo-500 to-violet-600 text-white font-bold flex items-center justify-center">
                  {m.name[0]}
                </span>
                <div className="text-left">
                  <p className="font-bold text-slate-900 text-sm">{m.name}</p>
                  <p className="text-xs text-slate-500">{m.role}</p>
                </div>
              </div>
            ))}
          </Reveal>
        </div>
      </section>

      {/* ── CTA ke landing page ── */}
      <section className="px-6 pb-24 bg-white">
        <div className="relative max-w-5xl mx-auto overflow-hidden rounded-3xl bg-gradient-to-br from-indigo-600 via-violet-600 to-purple-700 px-8 py-16 text-center text-white shadow-2xl shadow-indigo-500/30">
          <div aria-hidden="true" className="absolute inset-0 opacity-40" style={{
            backgroundImage: "radial-gradient(rgba(255,255,255,0.35) 1px, transparent 1px)",
            backgroundSize: "20px 20px",
            ...fade("radial-gradient(ellipse at center, black 20%, transparent 70%)"),
          }} />
          <p aria-hidden="true" lang="ja" className="pointer-events-none select-none absolute -left-6 -bottom-16 text-[12rem] font-bold leading-none text-white/10">
            憶
          </p>
          <div className="relative">
            <h2 className="text-3xl md:text-4xl font-extrabold mb-4 leading-tight">
              Siap membuat rapatmu lebih mudah diingat?
            </h2>
            <p className="text-indigo-100 mb-8">Lihat cara kerjanya dan mulai pakai Kioku.</p>
            <Link href="/"
              className="inline-flex items-center justify-center gap-2 bg-white text-indigo-700 hover:bg-indigo-50 font-bold px-8 py-4 rounded-xl transition shadow-lg text-sm">
              Mulai pakai Kioku <ArrowRight size={15} />
            </Link>
          </div>
        </div>
      </section>

      <footer className="bg-slate-900 py-8">
        <p className="text-center text-xs text-slate-500">© {new Date().getFullYear()} Kioku · Self-hosted · Open source (MIT)</p>
      </footer>
    </div>
  );
}
