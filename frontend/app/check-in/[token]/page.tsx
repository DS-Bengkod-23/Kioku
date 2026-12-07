"use client";

import { useEffect, useState } from "react";
import {
  CheckCircle2,
  ArrowRight,
  AlertCircle,
  Clock,
  MapPin,
  FileText,
  ListChecks,
  Loader2,
  Lock,
  Download,
} from "lucide-react";
import { toast } from "sonner";
import { getCheckin, confirmCheckin, updateCheckinActionItem, downloadCheckinNotulenPdf } from "@/lib/api";
import { extractApiError } from "@/lib/utils";
import KiokuLogo from "@/components/brand/KiokuLogo";
import type { NotulenMeta } from "@/types";

interface CheckInPageProps {
  params: { token: string };
}

interface ActionItem {
  id: string;
  task: string;
  due_date?: string | null;
  status: "open" | "done";
}

interface Summary {
  tldr: string;
  decisions: string[];
  topics: string[];
}

interface MeetingInfo {
  meeting_id: string;
  meeting_title: string;
  scheduled_at: string;
  location: string;
  participant_name: string;
  already_checked_in: boolean;
  attendance_locked?: boolean;
  processing_status?: string | null;
  notulen?: NotulenMeta | null;
  summary?: Summary | null;
  action_items?: ActionItem[];
}

const IN_PROGRESS_STATUSES = ["queued", "transcribing", "diarizing", "extracting"];

const PROCESSING_LABEL: Record<string, string> = {
  queued: "Menunggu antrian...",
  transcribing: "Sedang transkripsi audio...",
  diarizing: "Mengidentifikasi pembicara...",
  extracting: "Membuat ringkasan...",
};

export default function CheckInPage({ params }: CheckInPageProps) {
  const [meetingInfo, setMeetingInfo] = useState<MeetingInfo | null>(null);
  const [tokenError, setTokenError] = useState(false);
  const [checkedIn, setCheckedIn] = useState(false);
  const [loading, setLoading] = useState(false);
  const [initialLoading, setInitialLoading] = useState(true);
  const [isDownloadingPdf, setIsDownloadingPdf] = useState(false);

  // Local action items state for optimistic toggle
  const [actionItems, setActionItems] = useState<ActionItem[]>([]);
  // Track which item ids are being toggled
  const [togglingIds, setTogglingIds] = useState<Set<string>>(new Set());
  const [pdfDownloading, setPdfDownloading] = useState(false);

  useEffect(() => {
    getCheckin(params.token)
      .then((data) => {
        setMeetingInfo(data);
        if (data.already_checked_in) setCheckedIn(true);
        if (data.action_items) {
          setActionItems(data.action_items);
        }
      })
      .catch(() => setTokenError(true))
      .finally(() => setInitialLoading(false));
  }, [params.token]);

  const handleCheckIn = async () => {
    setLoading(true);
    try {
      await confirmCheckin(params.token);
      setCheckedIn(true);
    } catch (err: any) {
      const status = err?.response?.status;
      if (status === 404) {
        // Token benar-benar tidak ditemukan/invalid — baru tampilkan halaman error penuh.
        setTokenError(true);
      } else if (status === 403) {
        // 403 "Absensi sudah ditutup"/"Waktu absensi sudah berakhir" —
        // link-nya tetap valid, cuma presensinya sudah tertutup. Jangan hancurkan
        // seluruh halaman, cukup tampilkan pesannya dan perbarui status lokal.
        toast.error(extractApiError(err, "Gagal melakukan check-in. Coba lagi."));
        setMeetingInfo((prev) => (prev ? { ...prev, attendance_locked: true } : prev));
      } else {
        // Network error/500/dll — bukan berarti presensi ditutup, jangan ubah
        // attendance_locked supaya user bisa coba lagi.
        toast.error(extractApiError(err, "Gagal melakukan check-in. Coba lagi."));
      }
    } finally {
      setLoading(false);
    }
  };

  const handleToggleActionItem = async (item: ActionItem) => {
    if (togglingIds.has(item.id)) return;
    const newStatus = item.status === "done" ? "open" : "done";

    // Optimistic update
    setActionItems((prev) =>
      prev.map((a) => (a.id === item.id ? { ...a, status: newStatus } : a))
    );
    setTogglingIds((prev) => new Set(prev).add(item.id));

    try {
      await updateCheckinActionItem(params.token, item.id, newStatus);
    } catch {
      // Revert on error
      setActionItems((prev) =>
        prev.map((a) => (a.id === item.id ? { ...a, status: item.status } : a))
      );
    } finally {
      setTogglingIds((prev) => {
        const next = new Set(prev);
        next.delete(item.id);
        return next;
      });
    }
  };

  const handleDownloadPdf = async () => {
    if (!meetingInfo) return;
    setPdfDownloading(true);
    try {
      await downloadCheckinNotulenPdf(params.token, meetingInfo.meeting_title);
    } catch (err: any) {
      toast.error(extractApiError(err, "Gagal mengunduh notulen PDF. Coba lagi."));
    } finally {
      setPdfDownloading(false);
    }
  };

  const formatDate = (iso: string) =>
    new Date(iso).toLocaleDateString("id-ID", {
      weekday: "long",
      day: "numeric",
      month: "long",
      year: "numeric",
      hour: "2-digit",
      minute: "2-digit",
    });

  const formatShortDateTime = (iso: string) =>
    new Date(iso).toLocaleDateString("id-ID", {
      day: "numeric",
      month: "short",
      year: "numeric",
      hour: "2-digit",
      minute: "2-digit",
    });

  const notulenReady = meetingInfo?.notulen?.status === "published";
  const isDraftReview =
    !notulenReady &&
    (meetingInfo?.notulen?.status === "draft" || meetingInfo?.processing_status === "completed");

  return (
    <div className="min-h-screen bg-ink-50 text-ink-900 font-sans flex flex-col">
      {/* Header */}
      <header className="bg-white border-b border-ink-100 sticky top-0 z-10">
        <div className="max-w-7xl mx-auto px-6 h-14 flex items-center justify-between">
          <KiokuLogo />
          <span className="text-xs text-ink-400 font-medium">Portal Peserta</span>
        </div>
      </header>

      {/* Main */}
      <main className="flex-1 max-w-7xl mx-auto w-full px-6 py-8 space-y-6">

        {/* Loading */}
        {initialLoading && (
          <div className="flex flex-col items-center py-24 gap-3 text-ink-400">
            <Loader2 size={28} className="animate-spin text-brand-400" />
            <p className="text-sm">Memvalidasi undangan...</p>
          </div>
        )}

        {/* Token error */}
        {!initialLoading && tokenError && (
          <div className="bg-white border border-ink-200 rounded-2xl p-10 text-center flex flex-col items-center gap-3 shadow-sm">
            <div className="h-14 w-14 rounded-full bg-rose-50 text-rose-400 flex items-center justify-center">
              <AlertCircle size={28} />
            </div>
            <div>
              <h2 className="text-base font-bold text-ink-900 mb-1">Link Tidak Valid</h2>
              <p className="text-sm text-ink-400">Link undangan ini sudah tidak berlaku atau tidak ditemukan.</p>
            </div>
          </div>
        )}

        {/* Portal content */}
        {!initialLoading && !tokenError && meetingInfo && (
          <>
            {/* Meeting hero card */}
            <div className="bg-white border border-ink-200 shadow-sm rounded-2xl p-6 md:p-8">
              <div className="space-y-3">
                <p className="text-brand-600 text-xs font-semibold uppercase tracking-widest">Undangan Rapat</p>
                <h1 className="font-display text-xl font-bold leading-snug text-ink-900">{meetingInfo.meeting_title}</h1>
                <div className="flex flex-col gap-1.5 text-sm text-ink-500">
                  <span className="flex items-center gap-2">
                    <Clock size={13} className="shrink-0 text-brand-400" />
                    {formatDate(meetingInfo.scheduled_at)}
                  </span>
                  {meetingInfo.location && (
                    <span className="flex items-center gap-2">
                      <MapPin size={13} className="shrink-0 text-brand-400" />
                      {meetingInfo.location}
                    </span>
                  )}
                </div>
                <div className="pt-2 border-t border-ink-100">
                  <p className="text-sm text-ink-600">
                    Halo, <span className="font-bold text-ink-900">{meetingInfo.participant_name}</span>!
                  </p>
                </div>
              </div>
            </div>

            {/* Grid 2 kolom: Presensi (kiri) — Notulen + Action Items (kanan) */}
            <div className="grid grid-cols-1 lg:grid-cols-3 gap-6">
              <div className="lg:col-span-1 space-y-6">
            {/* KARTU 1: PRESENSI */}
            <div className="bg-white border border-ink-200 rounded-2xl shadow-sm overflow-hidden">
              <div className="px-5 py-3.5 border-b border-ink-100 flex items-center gap-2">
                <CheckCircle2 size={14} className="text-brand-500" />
                <h2 className="text-xs font-bold text-ink-700 uppercase tracking-wider">Presensi</h2>
              </div>
              <div className="p-5">
                {checkedIn ? (
                  <div className="flex items-center gap-4 bg-emerald-50 border border-emerald-100 rounded-xl p-4">
                    <div className="h-10 w-10 rounded-full bg-emerald-500 text-white flex items-center justify-center shrink-0">
                      <CheckCircle2 size={20} />
                    </div>
                    <div>
                      <p className="text-sm font-bold text-emerald-700">Kehadiran Tercatat</p>
                      <p className="text-xs text-emerald-600 mt-0.5">Terima kasih sudah hadir di rapat ini.</p>
                    </div>
                  </div>
                ) : meetingInfo.attendance_locked ? (
                  <div className="flex items-center gap-4 bg-rose-50 border border-rose-100 rounded-xl p-4">
                    <div className="h-10 w-10 rounded-full bg-rose-500 text-white flex items-center justify-center shrink-0">
                      <Lock size={18} />
                    </div>
                    <div>
                      <p className="text-sm font-bold text-rose-700">Presensi Ditutup</p>
                      <p className="text-xs text-rose-500 mt-0.5">Waktu check-in sudah berakhir.</p>
                    </div>
                  </div>
                ) : (
                  <button
                    onClick={handleCheckIn}
                    disabled={loading}
                    className="w-full bg-brand-900 hover:bg-brand-800 disabled:opacity-60 text-white font-semibold text-sm py-3.5 px-4 rounded-xl transition-all flex items-center justify-center gap-2"
                  >
                    {loading ? (
                      <Loader2 size={16} className="animate-spin" />
                    ) : (
                      <><CheckCircle2 size={15} /> Presensi Sekarang</>
                    )}
                  </button>
                )}
              </div>
            </div>
              </div>

              <div className="lg:col-span-2 space-y-6">
            {/* KARTU 2: NOTULEN */}
            <div className="bg-white border border-ink-200 rounded-2xl shadow-sm overflow-hidden">
              <div className="px-5 py-3.5 border-b border-ink-100 flex items-center justify-between gap-2 flex-wrap">
                <div className="flex items-center gap-2 flex-wrap">
                  <FileText size={14} className="text-brand-500" />
                  <h2 className="text-xs font-bold text-ink-700 uppercase tracking-wider">Notulen</h2>
                  {notulenReady && meetingInfo.notulen && (
                    <span className="text-[11px] font-medium text-ink-500">
                      · Versi {meetingInfo.notulen.current_version ?? 1}
                      {meetingInfo.notulen.has_unsent_changes && meetingInfo.notulen.edited_at
                        ? ` · Diperbarui ${formatShortDateTime(meetingInfo.notulen.edited_at)}`
                        : ""}
                    </span>
                  )}
                </div>
                {notulenReady && meetingInfo.summary && (
                  <button
                    onClick={handleDownloadPdf}
                    disabled={pdfDownloading}
                    className="inline-flex items-center gap-1.5 text-xs font-semibold text-brand-600 hover:text-brand-800 bg-brand-50 hover:bg-brand-100 disabled:opacity-50 px-3 py-1.5 rounded-lg transition"
                  >
                    {pdfDownloading ? <Loader2 size={11} className="animate-spin" /> : <Download size={11} />}
                    {pdfDownloading ? "Mengunduh..." : "Unduh PDF"}
                  </button>
                )}
              </div>
              <div className="p-5">
                {!meetingInfo.processing_status ? (
                  <div className="text-center py-6 text-ink-400">
                    <FileText size={28} className="mx-auto mb-2 opacity-30" />
                    <p className="text-sm">Rekaman rapat belum diupload.</p>
                  </div>
                ) : IN_PROGRESS_STATUSES.includes(meetingInfo.processing_status) ? (
                  <div className="flex items-center gap-3 bg-brand-50 border border-brand-100 rounded-xl p-4">
                    <Loader2 size={18} className="animate-spin text-brand-500 shrink-0" />
                    <div>
                      <p className="text-sm font-medium text-brand-700">Sedang Diproses</p>
                      <p className="text-xs text-brand-500 mt-0.5">{PROCESSING_LABEL[meetingInfo.processing_status] ?? "Sedang diproses..."}</p>
                    </div>
                  </div>
                ) : meetingInfo.processing_status === "failed" ? (
                  <div className="flex items-center gap-3 bg-rose-50 border border-rose-100 rounded-xl p-4">
                    <AlertCircle size={18} className="text-rose-400 shrink-0" />
                    <p className="text-sm text-rose-600">Pemrosesan rekaman gagal.</p>
                  </div>
                ) : isDraftReview ? (
                  <div className="flex items-center gap-3 bg-amber-50 border border-amber-200 rounded-xl p-4">
                    <Clock size={18} className="text-amber-600 shrink-0" />
                    <p className="text-sm text-amber-800 font-medium">Notulen sedang ditinjau organizer.</p>
                  </div>
                ) : notulenReady && meetingInfo.summary ? (
                  <div className="space-y-4">
                    <div className="bg-ink-50 rounded-xl p-4">
                      <p className="text-[10px] font-bold text-ink-400 uppercase tracking-widest mb-2">Ringkasan</p>
                      <p className="text-sm text-ink-700 leading-relaxed">{meetingInfo.summary.tldr}</p>
                    </div>
                    {meetingInfo.summary.decisions.length > 0 && (
                      <div>
                        <p className="text-[10px] font-bold text-ink-400 uppercase tracking-widest mb-2">Keputusan</p>
                        <ul className="space-y-1.5">
                          {meetingInfo.summary.decisions.map((d, i) => (
                            <li key={i} className="text-sm text-ink-700 flex gap-2">
                              <span className="text-brand-400 shrink-0 mt-0.5">•</span> {d}
                            </li>
                          ))}
                        </ul>
                      </div>
                    )}
                    {meetingInfo.summary.topics.length > 0 && (
                      <div>
                        <p className="text-[10px] font-bold text-ink-400 uppercase tracking-widest mb-2">Topik</p>
                        <div className="flex flex-wrap gap-1.5">
                          {meetingInfo.summary.topics.map((t, i) => (
                            <span key={i} className="px-2.5 py-1 bg-brand-50 text-brand-600 border border-brand-100 rounded-full text-xs font-medium">{t}</span>
                          ))}
                        </div>
                      </div>
                    )}
                  </div>
                ) : (
                  <div className="text-center py-6 text-ink-400">
                    <FileText size={28} className="mx-auto mb-2 opacity-30" />
                    <p className="text-sm">Notulen belum tersedia.</p>
                  </div>
                )}
              </div>
            </div>

            {/* KARTU 3: ACTION ITEMS */}
            <div className="bg-white border border-ink-200 rounded-2xl shadow-sm overflow-hidden">
              <div className="px-5 py-3.5 border-b border-ink-100 flex items-center gap-2">
                <ListChecks size={14} className="text-brand-500" />
                <h2 className="text-xs font-bold text-ink-700 uppercase tracking-wider">Action Items Saya</h2>
                {actionItems.length > 0 && (
                  <span className="ml-auto text-[10px] font-bold bg-brand-50 text-brand-600 border border-brand-100 px-2 py-0.5 rounded-full">
                    {actionItems.filter(a => a.status === "done").length}/{actionItems.length} selesai
                  </span>
                )}
              </div>
              <div className="p-5">
                {actionItems.length === 0 ? (
                  <div className="text-center py-6 text-ink-400">
                    <ListChecks size={28} className="mx-auto mb-2 opacity-30" />
                    <p className="text-sm">Tidak ada action item untuk Anda.</p>
                  </div>
                ) : (
                  <ul className="space-y-2">
                    {actionItems.map((item) => {
                      const isDone = item.status === "done";
                      const isToggling = togglingIds.has(item.id);
                      return (
                        <li
                          key={item.id}
                          className={`flex items-start gap-3 p-3 rounded-xl border transition-all duration-200 ${
                            isDone ? "bg-ink-50 border-ink-100" : "bg-white border-ink-200 hover:border-brand-200"
                          }`}
                        >
                          <button
                            onClick={() => handleToggleActionItem(item)}
                            disabled={isToggling}
                            title={isDone ? "Tandai sebagai Open" : "Tandai sebagai Selesai"}
                            className={`mt-0.5 shrink-0 h-5 w-5 rounded-full border-2 flex items-center justify-center transition-all duration-200 focus:outline-none focus:ring-2 focus:ring-offset-1 ${
                              isToggling ? "opacity-50 cursor-wait" : "cursor-pointer"
                            } ${isDone
                              ? "bg-emerald-500 border-emerald-500 text-white focus:ring-emerald-400"
                              : "border-ink-300 hover:border-brand-400 focus:ring-brand-400"
                            }`}
                          >
                            {isToggling ? (
                              <Loader2 size={10} className="animate-spin" />
                            ) : isDone ? (
                              <svg width="9" height="7" viewBox="0 0 9 7" fill="none">
                                <path d="M1 3.5L3.5 6L8 1" stroke="white" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
                              </svg>
                            ) : null}
                          </button>

                          <div className="flex-1 min-w-0">
                            <p className={`text-sm leading-snug transition-all duration-200 ${
                              isDone ? "line-through text-ink-400" : "text-ink-700 font-medium"
                            }`}>
                              {item.task}
                            </p>
                            {item.due_date && (
                              <p className="text-xs text-ink-400 mt-0.5 flex items-center gap-1">
                                <Clock size={10} />
                                {new Date(item.due_date).toLocaleDateString("id-ID", { day: "numeric", month: "long", year: "numeric" })}
                              </p>
                            )}
                          </div>

                          <button
                            onClick={() => handleToggleActionItem(item)}
                            disabled={isToggling}
                            className={`text-[10px] font-bold px-2 py-0.5 rounded-full shrink-0 transition-all duration-200 border ${
                              isToggling ? "opacity-50 cursor-wait" : "cursor-pointer"
                            } ${isDone
                              ? "bg-emerald-50 text-emerald-600 border-emerald-200"
                              : "bg-ink-50 text-ink-500 border-ink-200 hover:bg-brand-50 hover:text-brand-600 hover:border-brand-200"
                            }`}
                          >
                            {isDone ? "✓ Selesai" : "Open"}
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                )}
              </div>
            </div>
              </div>
            </div>
          </>
        )}
      </main>

      <footer className="py-5 text-center text-[11px] text-ink-400 border-t border-ink-100 bg-white">
        © {new Date().getFullYear()} Kioku Platform
      </footer>
    </div>
  );
}
