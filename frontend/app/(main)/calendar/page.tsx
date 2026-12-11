"use client";

import React, { useEffect, useState, useMemo } from "react";
import Link from "next/link";
import { ChevronLeft, ChevronRight, Calendar as CalendarIcon, CalendarCheck, Clock, MapPin } from "lucide-react";
import { cn } from "@/lib/utils";
import { useMeetings } from "@/hooks/useMeetings";
import { useCalendarStatus } from "@/hooks/useCalendar";
import { getGoogleCalendarConnectUrl } from "@/lib/api";
import type { MeetingListItem, MeetingStatus } from "@/types";

const STATUS_DOT: Record<MeetingStatus, string> = {
  scheduled: "bg-brand-500",
  completed: "bg-emerald-600",
  cancelled: "bg-red-400",
};

const WEEKDAY_LABELS = ["Min", "Sen", "Sel", "Rab", "Kam", "Jum", "Sab"];

function dateKey(d: Date) {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

function isSameDay(a: Date, b: Date) {
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
}

export default function CalendarPage() {
  const [today, setToday] = useState<Date | null>(null);
  const [currentMonth, setCurrentMonth] = useState<Date | null>(null);
  const [selectedDate, setSelectedDate] = useState<Date | null>(null);

  useEffect(() => {
    const now = new Date();
    setToday(now);
    setCurrentMonth(new Date(now.getFullYear(), now.getMonth(), 1));
    setSelectedDate(now);
  }, []);

  // Ambil meeting user dalam 1 request (limit dibatasi 100 oleh backend,
  // le=100 di routers/meetings.py), lalu dikelompokkan per tanggal di client.
  // Cukup untuk skala tim kecil-menengah; kalau >100 meeting dibutuhkan
  // sekaligus, backend perlu filter date_from/date_to (lihat Bug 7).
  const { data, isLoading, isError } = useMeetings({ limit: 100 });

  // Banner "hubungkan Calendar" cuma di sini, bukan pindahin manajemen koneksinya —
  // status/disconnect tetap di Profile (satu sumber kebenaran), ini cuma jalan
  // pintas biar gak kelewat karena orang jarang buka Profile tanpa alasan spesifik.
  const { data: calendarStatus, isLoading: isCalendarLoading } = useCalendarStatus();
  const showConnectCalendarBanner = !isCalendarLoading && !calendarStatus?.connected;

  const meetingsByDate = useMemo(() => {
    const map = new Map<string, MeetingListItem[]>();
    for (const m of data?.items ?? []) {
      const key = dateKey(new Date(m.scheduled_at));
      if (!map.has(key)) map.set(key, []);
      map.get(key)!.push(m);
    }
    return map;
  }, [data?.items]);

  const monthLabel = currentMonth
    ? currentMonth.toLocaleDateString("id-ID", { month: "long", year: "numeric" })
    : "";

  const gridDays = useMemo(() => {
    if (!currentMonth) return [];
    const startOffset = currentMonth.getDay(); // 0 = Minggu
    const gridStart = new Date(currentMonth);
    gridStart.setDate(currentMonth.getDate() - startOffset);

    const daysInMonth = new Date(currentMonth.getFullYear(), currentMonth.getMonth() + 1, 0).getDate();
    const totalCellsNeeded = startOffset + daysInMonth;
    const rows = Math.ceil(totalCellsNeeded / 7);
    const totalCells = rows * 7;

    return Array.from({ length: totalCells }, (_, i) => {
      const d = new Date(gridStart);
      d.setDate(gridStart.getDate() + i);
      return d;
    });
  }, [currentMonth]);

  const selectedMeetings = selectedDate ? (meetingsByDate.get(dateKey(selectedDate)) ?? []) : [];

  const handlePrevMonth = () =>
    setCurrentMonth((m) => (m ? new Date(m.getFullYear(), m.getMonth() - 1, 1) : m));
  const handleNextMonth = () =>
    setCurrentMonth((m) => (m ? new Date(m.getFullYear(), m.getMonth() + 1, 1) : m));

  return (
    <div className="w-full min-h-screen bg-ink-50 text-ink-900 font-sans pb-16">
      <main className="max-w-7xl mx-auto px-6 pt-6 space-y-6">
        {/* HERO */}
        <div className="bg-white border border-ink-200 shadow-sm rounded-2xl p-6 md:p-8 flex flex-col lg:flex-row lg:items-center justify-between gap-6 animate-in fade-in-0 slide-in-from-bottom-3 duration-300">
          <div>
            <h1 className="font-display text-2xl font-bold text-ink-900 flex items-center gap-2.5">
              <CalendarIcon className="text-brand-600" size={24} /> Kalender Rapat
            </h1>
            <p className="text-ink-500 text-sm mt-1">Lihat jadwal rapat kamu dalam tampilan bulanan.</p>
          </div>

          <div className="flex items-center gap-3">
            <button
              onClick={handlePrevMonth}
              className="p-2 rounded-xl bg-white border border-ink-200 text-ink-500 hover:text-ink-900 transition shadow-sm"
            >
              <ChevronLeft size={16} />
            </button>
            <span className="font-display text-sm font-bold text-ink-900 w-32 text-center capitalize">{monthLabel}</span>
            <button
              onClick={handleNextMonth}
              className="p-2 rounded-xl bg-white border border-ink-200 text-ink-500 hover:text-ink-900 transition shadow-sm"
            >
              <ChevronRight size={16} />
            </button>
          </div>
        </div>

        {/* Banner ajakan hubungkan Google Calendar — cuma muncul kalau belum connect */}
        {showConnectCalendarBanner && (
          <div className="bg-brand-50 border border-brand-100 rounded-2xl p-4 md:p-5 flex flex-col sm:flex-row items-start sm:items-center justify-between gap-4 animate-in fade-in-0 slide-in-from-bottom-2 duration-300">
            <div className="flex items-center gap-3">
              <div className="p-2.5 rounded-xl bg-white text-brand-600 shrink-0">
                <CalendarCheck size={18} />
              </div>
              <div>
                <p className="text-sm font-bold text-ink-900">Rapatmu belum otomatis masuk ke Google Calendar</p>
                <p className="text-xs text-ink-500 mt-0.5">Hubungkan sekali, semua rapat berikutnya otomatis tersinkron.</p>
              </div>
            </div>
            <button
              onClick={() => { window.location.href = getGoogleCalendarConnectUrl(); }}
              className="shrink-0 px-4 py-2 rounded-xl text-xs font-bold bg-brand-900 text-white hover:bg-brand-800 transition shadow-sm"
            >
              Hubungkan
            </button>
          </div>
        )}

        {/* GRID + SELECTED DAY LIST */}
        <div className="grid grid-cols-1 lg:grid-cols-3 gap-6 animate-in fade-in-0 slide-in-from-bottom-2 duration-300">
          {/* CALENDAR GRID */}
          <div className="lg:col-span-2 bg-white border border-ink-200 shadow-sm rounded-2xl p-4">
            <div className="grid grid-cols-7 gap-1 mb-1">
              {WEEKDAY_LABELS.map((label) => (
                <div key={label} className="text-center text-[10px] font-bold text-ink-400 uppercase py-1.5">
                  {label}
                </div>
              ))}
            </div>
            <div className="grid grid-cols-7 gap-1">
              {currentMonth && selectedDate && today ? (
                gridDays.map((d, i) => {
                  const inMonth = d.getMonth() === currentMonth.getMonth();
                  const isToday = isSameDay(d, today);
                  const isSelected = isSameDay(d, selectedDate);
                  const dayMeetings = meetingsByDate.get(dateKey(d)) ?? [];

                  return (
                    <button
                      key={i}
                      onClick={() => setSelectedDate(d)}
                      className={cn(
                        "h-11 rounded-lg flex flex-col items-center justify-center gap-0.5 text-[11px] font-semibold transition",
                        !inMonth && "text-ink-300",
                        inMonth && !isSelected && "text-ink-700 hover:bg-ink-50",
                        isSelected && "bg-brand-600 text-white",
                        isToday && !isSelected && "ring-1 ring-brand-400 text-brand-700"
                      )}
                    >
                      <span>{d.getDate()}</span>
                      {dayMeetings.length > 0 && (
                        <div className="flex items-center gap-0.5">
                          {dayMeetings.slice(0, 3).map((m, idx) => (
                            <span
                              key={idx}
                              className={cn(
                                "h-1 w-1 rounded-full",
                                isSelected ? "bg-white" : STATUS_DOT[m.status]
                              )}
                            />
                          ))}
                        </div>
                      )}
                    </button>
                  );
                })
              ) : (
                Array.from({ length: 35 }, (_, i) => (
                  <div key={i} className="h-11 rounded-lg bg-ink-50 animate-pulse" />
                ))
              )}
            </div>
          </div>

          {/* SELECTED DAY MEETING LIST */}
          <div className="bg-white border border-ink-200 shadow-sm rounded-2xl p-4">
            <h2 className="text-xs font-bold text-ink-500 uppercase tracking-wide mb-3 min-h-[1rem]">
              {selectedDate
                ? selectedDate.toLocaleDateString("id-ID", { weekday: "long", day: "numeric", month: "long", year: "numeric" })
                : ""}
            </h2>

            {!selectedDate || isLoading ? (
              <div className="space-y-2">
                {[...Array(2)].map((_, i) => (
                  <div key={i} className="h-14 rounded-xl bg-ink-100 animate-pulse" />
                ))}
              </div>
            ) : isError ? (
              <p className="text-rose-400 text-xs">Gagal memuat data rapat.</p>
            ) : selectedMeetings.length > 0 ? (
              <div className="space-y-2">
                {selectedMeetings.map((m) => (
                  <Link
                    key={m.id}
                    href={`/meetings/${m.id}`}
                    className="block border border-ink-200 rounded-xl p-2.5 hover:border-brand-300 hover:bg-brand-50/30 transition"
                  >
                    <p className="text-sm font-bold text-ink-900 line-clamp-1">{m.title}</p>
                    <div className="flex items-center gap-3 mt-1.5 text-[11px] text-ink-500">
                      <span className="flex items-center gap-1">
                        <Clock size={11} />
                        {new Date(m.scheduled_at).toLocaleTimeString("id-ID", { hour: "2-digit", minute: "2-digit" })}
                      </span>
                      {m.location && (
                        <span className="flex items-center gap-1 line-clamp-1">
                          <MapPin size={11} /> {m.location}
                        </span>
                      )}
                    </div>
                  </Link>
                ))}
              </div>
            ) : (
              <p className="text-ink-400 text-xs italic py-6 text-center">Tidak ada rapat di tanggal ini.</p>
            )}
          </div>
        </div>
      </main>
    </div>
  );
}
