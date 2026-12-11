"use client";

import React, { useState } from "react";
import { Clock, User, Search } from "lucide-react";
import { cn } from "@/lib/utils";

interface TranscriptLine {
  timestamp: string;
  speakerId: string;
  speakerName: string;
  text: string;
}

interface TranscriptViewProps {
  lines: TranscriptLine[];
}

// Helper untuk menentukan warna badge berdasarkan Speaker ID
const getSpeakerStyle = (speakerId: string) => {
  switch (speakerId) {
    case "SPEAKER_00":
      return "bg-brand-50 text-brand-700 border-brand-200";
    case "SPEAKER_01":
      return "bg-brand-50 text-brand-700 border-brand-200";
    case "SPEAKER_02":
      return "bg-emerald-50 text-emerald-700 border-emerald-200";
    default:
      return "bg-ink-100 text-ink-600 border-ink-200";
  }
};

export default function TranscriptView({ lines }: TranscriptViewProps) {
  const [searchQuery, setSearchQuery] = useState("");

  // Fungsi untuk memfilter transkrip berdasarkan teks atau nama speaker
  const filteredLines = lines.filter(
    (line) =>
      line.text.toLowerCase().includes(searchQuery.toLowerCase()) ||
      line.speakerName.toLowerCase().includes(searchQuery.toLowerCase())
  );

  return (
    <div className="space-y-6 text-ink-700">
      {/* Bagian Atas: Judul & Search Bar */}
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-4 border-b border-ink-200 pb-4">
        <h3 className="text-sm font-bold text-ink-900">Transkrip Rapat</h3>

        {/* Search Input */}
        <div className="relative w-full sm:w-64">
          <Search size={14} className="absolute left-3 top-1/2 -translate-y-1/2 text-ink-500" />
          <input
            type="text"
            placeholder="Cari dalam transkrip..."
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            className="w-full bg-white border border-ink-300 rounded-lg pl-9 pr-4 py-1.5 text-xs text-ink-900 placeholder-ink-400 focus:outline-none focus:border-brand-400 focus:ring-1 focus:ring-brand-400/20 transition"
          />
        </div>
      </div>

      {/* Daftar Percakapan */}
      <div className="space-y-6 max-h-[400px] overflow-y-auto pr-2 custom-scrollbar">
        {filteredLines.length > 0 ? (
          filteredLines.map((line, idx) => (
            <div key={idx} className="flex gap-4 items-start group">
              {/* Timestamp */}
              <div className="flex items-center gap-1 text-ink-500 font-mono text-[11px] pt-1 shrink-0 w-16">
                <Clock size={11} />
                {line.timestamp}
              </div>

              {/* Konten Balon / Teks Percakapan */}
              <div className="space-y-1.5 flex-1">
                {/* Badge Speaker */}
                <div className={cn(
                  "inline-flex items-center gap-1 text-[10px] font-bold px-2 py-0.5 rounded border tracking-wide font-mono",
                  getSpeakerStyle(line.speakerId)
                )}>
                  <User size={10} />
                  {line.speakerName}
                </div>

                {/* Isi Teks */}
                <p className="text-xs text-ink-500 leading-relaxed font-normal group-hover:text-ink-700 transition">
                  {line.text}
                </p>
              </div>
            </div>
          ))
        ) : (
          <div className="text-center py-8 text-xs italic text-ink-500">
            Kata kunci &apos;{searchQuery}&apos; tidak ditemukan.
          </div>
        )}
      </div>
    </div>
  );
}
