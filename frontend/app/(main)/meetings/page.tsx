"use client";

import React, { useState, useEffect } from "react";
import Link from "next/link";
import { Search, Filter, Plus, ChevronDown, ChevronLeft, ChevronRight, Calendar, ClipboardList } from "lucide-react";
import { cn, readUserProfile } from "@/lib/utils";
import MeetingCard from "@/components/meetings/MeetingCard";
import DatePicker from "@/components/notulen/DatePicker";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { useMeetings, useSearchMeetings } from "@/hooks/useMeetings";
import type { MeetingsParams } from "@/lib/api";
import type { MeetingListItem } from "@/types";

const STATUS_MAP: Record<string, "Dijadwalkan" | "Selesai" | "Dibatalkan"> = {
  scheduled: "Dijadwalkan",
  completed: "Selesai",
  cancelled: "Dibatalkan",
};

const LIMIT = 9;

function formatDate(isoString: string) {
  return new Date(isoString).toLocaleDateString("id-ID", {
    weekday: "long",
    day: "numeric",
    month: "long",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export default function MeetingsDashboard() {
  const [searchQuery, setSearchQuery] = useState("");
  const [debouncedQuery, setDebouncedQuery] = useState("");
  const [statusFilter, setStatusFilter] = useState<string>("Semua Status");
  const [userName, setUserName] = useState("Pengguna");
  const [page, setPage] = useState(1);
  const [dateFrom, setDateFrom] = useState("");
  const [dateTo, setDateTo] = useState("");
  const [showDatePicker, setShowDatePicker] = useState(false);
  const [dateFromDraft, setDateFromDraft] = useState("");
  const [dateToDraft, setDateToDraft] = useState("");

  // Debounce search 300ms
  useEffect(() => {
    const timer = setTimeout(() => {
      setDebouncedQuery(searchQuery);
      setPage(1); // reset ke halaman 1 saat search berubah
    }, 300);
    return () => clearTimeout(timer);
  }, [searchQuery]);

  // Reset halaman saat filter status berubah
  useEffect(() => { setPage(1); }, [statusFilter]);

  // Reset halaman saat filter tanggal berubah
  useEffect(() => { setPage(1); }, [dateFrom, dateTo]);

  // Ambil nama dari localStorage untuk sapaan
  useEffect(() => {
    const profile = readUserProfile();
    if (profile.name) setUserName(profile.name.split(" ")[0]);
  }, []);

  const apiStatus = statusFilter === "Semua Status" ? undefined : (
    statusFilter === "Dijadwalkan" ? "scheduled" :
    statusFilter === "Selesai" ? "completed" : "cancelled"
  ) as MeetingsParams["status"];

  const { data: meetingsData, isLoading, isError } = useMeetings(
    debouncedQuery
      ? undefined
      : {
          status: apiStatus,
          page,
          limit: LIMIT,
          date_from: dateFrom || undefined,
          date_to: dateTo || undefined,
        },
    { enabled: !debouncedQuery }
  );
  const { data: searchData, isLoading: isSearching } = useSearchMeetings(debouncedQuery, {
    page,
    limit: LIMIT,
    date_from: dateFrom || undefined,
    date_to: dateTo || undefined,
  });

  // Hitung jumlah rapat per status — pakai endpoint yang sama dengan limit=1
  // supaya payload kecil, "total" sudah dihitung backend sebelum pagination.
  const { data: scheduledStat } = useMeetings({ status: "scheduled", page: 1, limit: 1 });
  const { data: completedStat } = useMeetings({ status: "completed", page: 1, limit: 1 });
  const { data: cancelledStat } = useMeetings({ status: "cancelled", page: 1, limit: 1 });

  const statScheduled = scheduledStat?.total ?? 0;
  const statCompleted = completedStat?.total ?? 0;
  const statCancelled = cancelledStat?.total ?? 0;
  const stats = {
    total: statScheduled + statCompleted + statCancelled,
    scheduled: statScheduled,
    completed: statCompleted,
    cancelled: statCancelled,
  };

  const rawItems: MeetingListItem[] = debouncedQuery
    ? (searchData?.items ?? [])
    : (meetingsData?.items ?? []);

  const total = debouncedQuery ? (searchData?.total ?? 0) : (meetingsData?.total ?? 0);
  const totalPages = Math.ceil(total / LIMIT);

  const meetings = rawItems.map((m) => ({
    id: m.id,
    title: m.title,
    status: STATUS_MAP[m.status] ?? "Dijadwalkan",
    date: formatDate(m.scheduled_at),
    location: m.location ?? "–",
    totalParticipants: m.participant_count ?? 0,
    attendedParticipants: m.attendance_count ?? 0,
    hasTranscript: m.notulen_status === "published",
    isDraft: m.notulen_status === "draft",
    hasRecording: m.has_recording ?? false,
  }));

  const loading = isLoading || isSearching;

  return (
    <div className="w-full min-h-screen bg-ink-50 text-ink-900 font-sans pb-16">
      <main className="max-w-7xl mx-auto px-6 pt-6 space-y-6">
        {/* HERO: greeting + CTA + ringkasan stat digabung jadi satu panel */}
        <div className="bg-white border border-ink-200 shadow-sm rounded-2xl p-6 md:p-8 flex flex-col lg:flex-row lg:items-center justify-between gap-6 animate-in fade-in-0 slide-in-from-bottom-3 duration-300">
          <div>
            <h1 className="font-display text-2xl font-bold text-ink-900">Halo, {userName}</h1>
            <p className="text-ink-500 text-sm mt-1">Kelola dan tinjau rapat pintar kamu dari sini.</p>
            <Link
              href="/meetings/new"
              className="inline-flex items-center gap-1.5 mt-4 px-4 py-2.5 rounded-xl bg-brand-900 hover:bg-brand-800 text-white text-sm font-semibold transition-all duration-200"
            >
              <Plus size={15} />
              Buat Rapat
            </Link>
          </div>

          <div className="flex items-center gap-6 sm:gap-8">
            <div>
              <p className="font-display text-4xl font-bold text-brand-600">{stats.total}</p>
              <span className="text-[11px] font-bold text-ink-500 uppercase tracking-wide">Total Rapat</span>
            </div>
            <div className="h-10 w-px bg-ink-200 shrink-0" />
            <div className="flex gap-5 sm:gap-6">
              {[
                { label: "Dijadwalkan", val: stats.scheduled },
                { label: "Selesai", val: stats.completed },
                { label: "Dibatalkan", val: stats.cancelled },
              ].map((stat, i) => (
                <div key={i}>
                  <p className="font-display text-xl font-bold text-ink-900">{stat.val}</p>
                  <span className="text-[10px] font-semibold text-ink-500 uppercase tracking-wide">{stat.label}</span>
                </div>
              ))}
            </div>
          </div>
        </div>

        {/* UTILITY BAR — fokus pencarian & filter */}
        <div className="flex flex-col sm:flex-row items-stretch sm:items-center gap-3 animate-in fade-in-0 slide-in-from-bottom-2 duration-300">
          <div className="relative flex-1 max-w-md">
            <Search className="absolute left-3.5 top-1/2 -translate-y-1/2 text-ink-400" size={16} />
            <input
              type="text"
              placeholder="Cari rapat..."
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              className="w-full pl-10 pr-4 py-2.5 rounded-xl bg-white border border-ink-200 text-ink-900 text-sm placeholder-ink-400 focus:outline-none focus:border-brand-400 focus:ring-2 focus:ring-brand-400/20 transition-all shadow-sm"
            />
          </div>

          <div className="flex items-center gap-2">
            <div className="relative">
              <button
                type="button"
                onClick={() => {
                  setDateFromDraft(dateFrom);
                  setDateToDraft(dateTo);
                  setShowDatePicker((v) => !v);
                }}
                title="Cari berdasarkan tanggal"
                className="flex items-center gap-2 px-4 py-2.5 rounded-xl bg-white border border-ink-200 text-sm font-medium text-ink-600 hover:border-ink-300 transition-all outline-none shadow-sm"
              >
                <Calendar size={14} className="text-brand-500" />
                <span>{dateFrom || dateTo ? `${dateFrom || "…"} – ${dateTo || "…"}` : "Tanggal"}</span>
              </button>
              {showDatePicker && (
                <div className="absolute z-10 mt-2 p-4 bg-white border border-ink-200 rounded-xl shadow-lg space-y-3 w-64">
                  <div className="space-y-1.5">
                    <label className="text-[11px] font-semibold text-ink-500">Dari</label>
                    <DatePicker
                      value={dateFromDraft || null}
                      onChange={(v) => setDateFromDraft(v ?? "")}
                      variant="field"
                      fullWidth
                      allowClear={false}
                      className="w-full"
                    />
                  </div>
                  <div className="space-y-1.5">
                    <label className="text-[11px] font-semibold text-ink-500">Sampai</label>
                    <DatePicker
                      value={dateToDraft || null}
                      onChange={(v) => setDateToDraft(v ?? "")}
                      variant="field"
                      fullWidth
                      allowClear={false}
                      className="w-full"
                    />
                  </div>
                  <div className="flex gap-2 justify-end pt-1">
                    <button
                      type="button"
                      onClick={() => {
                        setDateFrom("");
                        setDateTo("");
                        setDateFromDraft("");
                        setDateToDraft("");
                        setShowDatePicker(false);
                      }}
                      className="text-[11px] text-ink-500 hover:text-ink-700 px-3 py-1.5 rounded-lg border border-ink-200 bg-white transition"
                    >
                      Reset
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        setDateFrom(dateFromDraft);
                        setDateTo(dateToDraft);
                        setShowDatePicker(false);
                      }}
                      className="text-[11px] text-white bg-brand-900 hover:bg-brand-800 px-3 py-1.5 rounded-lg transition"
                    >
                      Terapkan
                    </button>
                  </div>
                </div>
              )}
            </div>

            <DropdownMenu>
              <DropdownMenuTrigger className="flex items-center gap-2 px-4 py-2.5 rounded-xl bg-white border border-ink-200 text-sm font-medium text-ink-600 hover:border-ink-300 transition-all outline-none shadow-sm">
                <Filter size={14} className="text-brand-500" />
                <span>{statusFilter}</span>
                <ChevronDown size={13} className="opacity-50" />
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="bg-white border border-ink-200 text-ink-700 rounded-xl shadow-lg p-1 min-w-[160px]">
                {["Semua Status", "Dijadwalkan", "Selesai", "Dibatalkan"].map((status) => (
                  <DropdownMenuItem
                    key={status}
                    onClick={() => setStatusFilter(status)}
                    className="rounded-lg px-3 py-2 text-sm focus:bg-brand-600 focus:text-white cursor-pointer transition-colors"
                  >
                    {status}
                  </DropdownMenuItem>
                ))}
              </DropdownMenuContent>
            </DropdownMenu>
          </div>
        </div>

        {/* LIST CARDS */}
        {loading ? (
          <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-5">
            {[...Array(6)].map((_, i) => (
              <div key={i} className="h-44 rounded-2xl bg-ink-200/70 animate-pulse" />
            ))}
          </div>
        ) : isError ? (
          <div className="text-center py-20 bg-white border border-dashed border-rose-200 rounded-2xl">
            <p className="text-rose-400 text-sm">Gagal memuat data rapat. Pastikan backend sudah berjalan.</p>
          </div>
        ) : meetings.length > 0 ? (
          <>
            <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-5 animate-in fade-in-0 duration-300">
              {meetings.map((meeting) => (
                <MeetingCard key={meeting.id} {...meeting} />
              ))}
            </div>

            {totalPages > 1 && (
              <div className="flex items-center justify-center gap-2 pt-2">
                <button
                  onClick={() => setPage((p) => Math.max(1, p - 1))}
                  disabled={page === 1}
                  className="p-2 rounded-xl bg-white border border-ink-200 text-ink-500 hover:text-ink-900 disabled:opacity-30 disabled:cursor-not-allowed transition shadow-sm"
                >
                  <ChevronLeft size={15} />
                </button>
                <div className="flex items-center gap-1">
                  {Array.from({ length: totalPages }, (_, i) => i + 1).map((p) => (
                    <button
                      key={p}
                      onClick={() => setPage(p)}
                      className={cn(
                        "w-8 h-8 rounded-lg text-xs font-bold transition",
                        p === page
                          ? "bg-brand-600 text-white shadow-md shadow-ink-900/5"
                          : "text-ink-500 hover:text-ink-900 hover:bg-ink-100"
                      )}
                    >
                      {p}
                    </button>
                  ))}
                </div>
                <button
                  onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
                  disabled={page === totalPages}
                  className="p-2 rounded-xl bg-white border border-ink-200 text-ink-500 hover:text-ink-900 disabled:opacity-30 disabled:cursor-not-allowed transition shadow-sm"
                >
                  <ChevronRight size={15} />
                </button>
                <span className="text-xs text-ink-400 ml-1">{total} rapat</span>
              </div>
            )}
          </>
        ) : (
          <div className="text-center py-16 bg-white border border-dashed border-ink-200 rounded-2xl">
            <div className="mx-auto mb-4 h-12 w-12 rounded-2xl bg-ink-100 flex items-center justify-center">
              <ClipboardList size={22} className="text-ink-500" />
            </div>
            <p className="text-ink-700 font-semibold mb-1">
              {debouncedQuery ? "Rapat tidak ditemukan" : "Belum ada rapat"}
            </p>
            <p className="text-ink-400 text-sm mb-6">
              {debouncedQuery ? `Tidak ada hasil untuk "${debouncedQuery}"` : "Buat rapat pertama kamu dan mulai catat notulen otomatis."}
            </p>
            {!debouncedQuery && (
              <Link
                href="/meetings/new"
                className="inline-flex items-center gap-2 px-5 py-2.5 rounded-xl bg-brand-900 hover:bg-brand-800 text-white text-sm font-semibold transition"
              >
                <Plus size={15} /> Buat Rapat Pertama
              </Link>
            )}
          </div>
        )}
      </main>
    </div>
  );
}
